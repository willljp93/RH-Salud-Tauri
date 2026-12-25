use chrono::{NaiveDate, Utc};
use rusqlite::{params, Connection};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use uuid::Uuid;

use crate::auth::{record_auth_audit, require_admin};
use crate::ci::{normalize_grupo, validate_period, Ci11};
use crate::db::create_verified_backup;
use crate::error::{RhError, RhResult};
use crate::models::{
    BackupInfo, CatalogItem, ComparisonEstamentoRow, ComparisonMovement, ComparisonReport,
    DashboardChartData, DashboardChartPoint, DashboardFilter, DashboardKpiValue,
    DashboardSummaryResponse, DashboardWidget, FieldType, GroupSummary, MonthRecord, Role,
    SalaryScale, SchemaColumn, UserAccount, WorkerPageResult, WorkerQuery, WorkerRecord,
};
use crate::money::MoneyCents;

fn parse_field_type(raw: &str) -> FieldType {
    match raw {
        "money" => FieldType::Money,
        "integer" => FieldType::Integer,
        "ci11" => FieldType::Ci11,
        "catalog" => FieldType::Catalog,
        "boolean" => FieldType::Boolean,
        "date" => FieldType::Date,
        "decimal_percent" => FieldType::DecimalPercent,
        "long_text" => FieldType::LongText,
        "calculated" => FieldType::Calculated,
        _ => FieldType::Text,
    }
}

fn field_type_to_str(ft: FieldType) -> &'static str {
    match ft {
        FieldType::Money => "money",
        FieldType::Text => "text",
        FieldType::Integer => "integer",
        FieldType::Ci11 => "ci11",
        FieldType::Catalog => "catalog",
        FieldType::Boolean => "boolean",
        FieldType::Date => "date",
        FieldType::DecimalPercent => "decimal_percent",
        FieldType::LongText => "long_text",
        FieldType::Calculated => "calculated",
    }
}

pub fn list_months(conn: &Connection) -> RhResult<Vec<MonthRecord>> {
    let mut stmt = conn.prepare(
        "SELECT month_id, period, label, closed, source_note, created_at, updated_at
         FROM months ORDER BY period DESC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(MonthRecord {
                month_id: r.get(0)?,
                period: r.get(1)?,
                label: r.get(2)?,
                closed: r.get::<_, i64>(3)? != 0,
                source_note: r.get(4)?,
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get_month(conn: &Connection, month_id: &str) -> RhResult<MonthRecord> {
    conn.query_row(
        "SELECT month_id, period, label, closed, source_note, created_at, updated_at
         FROM months WHERE month_id = ?1",
        params![month_id],
        |r| {
            Ok(MonthRecord {
                month_id: r.get(0)?,
                period: r.get(1)?,
                label: r.get(2)?,
                closed: r.get::<_, i64>(3)? != 0,
                source_note: r.get(4)?,
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
            })
        },
    )
    .map_err(|_| RhError::NotFound(format!("Mes '{month_id}' no encontrado.")))
}

pub fn create_empty_month(
    conn: &Connection,
    actor: &UserAccount,
    period: &str,
    label: &str,
) -> RhResult<MonthRecord> {
    require_admin(actor)?;
    validate_period(period)?;
    let clean_label = if label.trim().is_empty() {
        period.trim()
    } else {
        label.trim()
    };

    let month_id = format!("m-{}", Uuid::new_v4());
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO months (month_id, period, label, closed, source_note, created_at, updated_at)
         VALUES (?1, ?2, ?3, 0, 'Creado manualmente', ?4, ?4)",
        params![month_id, period, clean_label, now],
    )
    .map_err(|e| RhError::Conflict(format!("No se pudo crear el mes {period}: {e}")))?;

    Ok(MonthRecord {
        month_id,
        period: period.to_string(),
        label: clean_label.to_string(),
        closed: false,
        source_note: "Creado manualmente".to_string(),
        created_at: now.clone(),
        updated_at: now,
    })
}

/// Copia transaccional de cualquier mes a un nuevo `month_id`.
pub fn copy_month(
    conn: &mut Connection,
    actor: &UserAccount,
    source_month_id: &str,
    target_period: &str,
    target_label: &str,
) -> RhResult<MonthRecord> {
    require_admin(actor)?;
    validate_period(target_period)?;
    let source = get_month(conn, source_month_id)?;

    let clean_label = if target_label.trim().is_empty() {
        target_period.trim()
    } else {
        target_label.trim()
    };

    let new_month_id = format!("m-{}", Uuid::new_v4());
    let now = Utc::now().to_rfc3339();
    let note = format!("Copiado desde {} ({})", source.label, source.period);
    let tx = conn.transaction()?;

    tx.execute(
        "INSERT INTO months (month_id, period, label, closed, source_note, created_at, updated_at)
         VALUES (?1, ?2, ?3, 0, ?4, ?5, ?5)",
        params![new_month_id, target_period, clean_label, note, now],
    )
    .map_err(|e| RhError::Conflict(format!("No se pudo copiar hacia {target_period}: {e}")))?;

    let mut stmt = tx.prepare(
        "SELECT row_order, estamento, nombre, categoria, grupo, ci, plaza, cargo, vinculo,
                plaza_ocupada, en_mision, fields_json, calculated_total_cents
         FROM workers WHERE month_id = ?1 ORDER BY row_order ASC",
    )?;
    let rows = stmt
        .query_map(params![source_month_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, i64>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, i64>(12)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    for (ord, est, nom, cat, grp, ci, plaza, crg, vin, occ, mis, fjson, calc) in rows {
        tx.execute(
            "INSERT INTO workers (
                id, month_id, row_order, estamento, nombre, categoria, grupo, ci, plaza, cargo,
                vinculo, plaza_ocupada, en_mision, excel_total_cents, fields_json,
                calculated_total_cents, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, NULL, ?14, ?15, ?16)",
            params![
                Uuid::new_v4().to_string(),
                new_month_id,
                ord,
                est,
                nom,
                cat,
                grp,
                ci,
                plaza,
                crg,
                vin,
                occ,
                mis,
                fjson,
                calc,
                now
            ],
        )?;
    }

    tx.commit()?;

    Ok(MonthRecord {
        month_id: new_month_id,
        period: target_period.to_string(),
        label: clean_label.to_string(),
        closed: false,
        source_note: note,
        created_at: now.clone(),
        updated_at: now,
    })
}

pub fn set_month_closed(
    conn: &Connection,
    actor: &UserAccount,
    month_id: &str,
    closed: bool,
) -> RhResult<Vec<MonthRecord>> {
    require_admin(actor)?;
    let month = get_month(conn, month_id)?;
    let now = Utc::now().to_rfc3339();

    conn.execute(
        "UPDATE months SET closed = ?1, updated_at = ?2 WHERE month_id = ?3",
        params![closed as i64, now, month_id],
    )?;

    let event = if closed {
        "month_closed"
    } else {
        "month_reopened"
    };
    let detail = format!(
        "Mes '{}' ({}) {} por {}.",
        month.label,
        month.period,
        if closed { "cerrado" } else { "reabierto" },
        actor.username
    );
    record_auth_audit(conn, event, &actor.username, Some(&actor.id), true, &detail)?;

    list_months(conn)
}

pub fn delete_month_with_backup(
    conn: &mut Connection,
    db_path: &Path,
    actor: &UserAccount,
    month_id: &str,
    typed_confirmation: Option<&str>,
) -> RhResult<BackupInfo> {
    require_admin(actor)?;
    if let Some(phrase) = typed_confirmation {
        ensure_danger_confirmation(actor, "ELIMINAR MES", phrase)?;
    }
    let month = get_month(conn, month_id)?;
    let backup = create_verified_backup(conn, db_path)?;

    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM audit_items WHERE month_id = ?1",
        params![month_id],
    )?;
    tx.execute("DELETE FROM workers WHERE month_id = ?1", params![month_id])?;
    tx.execute("DELETE FROM months WHERE month_id = ?1", params![month_id])?;
    tx.commit()?;

    let detail = format!(
        "Mes '{}' ({}) eliminado tras respaldo SHA-256 {}",
        month.label, month.period, backup.sha256
    );
    record_auth_audit(
        conn,
        "month_deleted",
        &actor.username,
        Some(&actor.id),
        true,
        &detail,
    )?;

    Ok(backup)
}

pub fn clear_month_with_backup(
    conn: &mut Connection,
    db_path: &Path,
    actor: &UserAccount,
    month_id: &str,
    typed_confirmation: &str,
) -> RhResult<BackupInfo> {
    ensure_danger_confirmation(actor, "VACIAR MES", typed_confirmation)?;
    let month = get_month(conn, month_id)?;
    let backup = create_verified_backup(conn, db_path)?;

    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM audit_items WHERE month_id = ?1",
        params![month_id],
    )?;
    tx.execute("DELETE FROM workers WHERE month_id = ?1", params![month_id])?;
    tx.execute(
        "UPDATE months SET updated_at = ?1 WHERE month_id = ?2",
        params![Utc::now().to_rfc3339(), month_id],
    )?;
    tx.commit()?;

    let detail = format!(
        "Mes '{}' ({}) vaciado tras respaldo SHA-256 {}",
        month.label, month.period, backup.sha256
    );
    record_auth_audit(
        conn,
        "month_cleared",
        &actor.username,
        Some(&actor.id),
        true,
        &detail,
    )?;

    Ok(backup)
}

pub fn reset_database_with_backup(
    conn: &mut Connection,
    db_path: &Path,
    actor: &UserAccount,
    typed_confirmation: &str,
) -> RhResult<BackupInfo> {
    ensure_danger_confirmation(actor, "RESTABLECER BASE", typed_confirmation)?;
    let backup = create_verified_backup(conn, db_path)?;

    let tx = conn.transaction()?;
    tx.execute("DELETE FROM audit_items", [])?;
    tx.execute("DELETE FROM workers", [])?;
    tx.execute("DELETE FROM months", [])?;
    tx.commit()?;

    let detail = format!(
        "Base operativa restablecida tras respaldo SHA-256 {}",
        backup.sha256
    );
    record_auth_audit(
        conn,
        "database_reset",
        &actor.username,
        Some(&actor.id),
        true,
        &detail,
    )?;

    Ok(backup)
}

pub fn get_schema(conn: &Connection) -> RhResult<Vec<SchemaColumn>> {
    let mut stmt = conn.prepare(
        "SELECT key, label, field_type, note, sort_order, visible, sums_to_total,
                excel_col, required, unique_in_month, default_value, catalog_key,
                formula, format, width, editable_by_role, exportable, locked_base
         FROM schema_columns ORDER BY sort_order ASC, key ASC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let ft_s: String = r.get(2)?;
            Ok(SchemaColumn {
                key: r.get(0)?,
                label: r.get(1)?,
                field_type: parse_field_type(&ft_s),
                note: r.get(3)?,
                sort_order: r.get(4)?,
                visible: r.get::<_, i64>(5)? != 0,
                sums_to_total: r.get::<_, i64>(6)? != 0,
                excel_col: r.get(7)?,
                required: r.get::<_, i64>(8)? != 0,
                unique_in_month: r.get::<_, i64>(9)? != 0,
                default_value: r.get(10)?,
                catalog_key: r.get(11)?,
                formula: r.get(12)?,
                format: r.get(13)?,
                width: r.get(14)?,
                editable_by_role: r.get(15)?,
                exportable: r.get::<_, i64>(16)? != 0,
                locked_base: r.get::<_, i64>(17)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn recalculate_open_month_totals(tx: &Connection) -> RhResult<()> {
    let mut sum_keys = Vec::new();
    let mut k_stmt = tx.prepare(
        "SELECT key FROM schema_columns WHERE sums_to_total = 1 AND field_type = 'money'",
    )?;
    for row in k_stmt.query_map([], |r| r.get::<_, String>(0))? {
        sum_keys.push(row?);
    }
    drop(k_stmt);

    let mut w_stmt = tx.prepare(
        "SELECT w.id, w.fields_json
         FROM workers w
         INNER JOIN months m ON m.month_id = w.month_id
         WHERE m.closed = 0",
    )?;
    let targets = w_stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(w_stmt);

    let now = Utc::now().to_rfc3339();
    for (id, fjson) in targets {
        let fields: BTreeMap<String, serde_json::Value> =
            serde_json::from_str(&fjson).unwrap_or_default();
        let total_cents: i64 = sum_keys
            .iter()
            .filter_map(|k| fields.get(k).and_then(|v| v.as_i64()))
            .sum();
        tx.execute(
            "UPDATE workers SET calculated_total_cents = ?1, updated_at = ?2 WHERE id = ?3",
            params![total_cents, now, id],
        )?;
    }
    Ok(())
}

pub fn save_schema_column(
    conn: &mut Connection,
    actor: &UserAccount,
    col: SchemaColumn,
) -> RhResult<Vec<SchemaColumn>> {
    require_admin(actor)?;
    let clean_key = col.key.trim();
    if clean_key.is_empty() {
        let msg = "La clave interna de la columna no puede estar vacía.";
        return Err(RhError::Validation(msg.into()));
    }
    if col.label.trim().is_empty() {
        let msg = "La etiqueta de la columna es obligatoria.";
        return Err(RhError::Validation(msg.into()));
    }

    let existing: Option<(String, i64)> = conn
        .query_row(
            "SELECT field_type, locked_base FROM schema_columns WHERE key = ?1",
            params![clean_key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();

    let (ft_str, locked_base) = match existing {
        Some((old_ft, 1)) => (old_ft, 1_i64),
        Some((_, 0)) => (field_type_to_str(col.field_type).to_string(), 0_i64),
        _ => (
            field_type_to_str(col.field_type).to_string(),
            col.locked_base as i64,
        ),
    };

    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO schema_columns (
            key, label, field_type, note, sort_order, visible, sums_to_total,
            excel_col, required, unique_in_month, default_value, catalog_key,
            formula, format, width, editable_by_role, exportable, locked_base
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
        ON CONFLICT(key) DO UPDATE SET
            label = excluded.label,
            field_type = excluded.field_type,
            note = excluded.note,
            sort_order = excluded.sort_order,
            visible = excluded.visible,
            sums_to_total = excluded.sums_to_total,
            excel_col = excluded.excel_col,
            required = excluded.required,
            unique_in_month = excluded.unique_in_month,
            default_value = excluded.default_value,
            catalog_key = excluded.catalog_key,
            formula = excluded.formula,
            format = excluded.format,
            width = excluded.width,
            editable_by_role = excluded.editable_by_role,
            exportable = excluded.exportable",
        params![
            clean_key,
            col.label.trim(),
            ft_str,
            col.note.trim(),
            col.sort_order,
            col.visible as i64,
            col.sums_to_total as i64,
            col.excel_col,
            col.required as i64,
            col.unique_in_month as i64,
            col.default_value,
            col.catalog_key,
            col.formula,
            col.format,
            col.width.max(60),
            col.editable_by_role,
            col.exportable as i64,
            locked_base
        ],
    )?;

    recalculate_open_month_totals(&tx)?;
    tx.commit()?;
    get_schema(conn)
}

pub fn delete_schema_column(
    conn: &mut Connection,
    actor: &UserAccount,
    key: &str,
) -> RhResult<Vec<SchemaColumn>> {
    require_admin(actor)?;
    let locked: i64 = conn
        .query_row(
            "SELECT locked_base FROM schema_columns WHERE key = ?1",
            params![key],
            |r| r.get(0),
        )
        .map_err(|_| RhError::NotFound(format!("Columna '{key}' no encontrada.")))?;

    if locked != 0 {
        let msg = "Las columnas base protegidas no pueden eliminarse.";
        return Err(RhError::Conflict(msg.into()));
    }

    let tx = conn.transaction()?;
    tx.execute("DELETE FROM schema_columns WHERE key = ?1", params![key])?;
    recalculate_open_month_totals(&tx)?;
    tx.commit()?;
    get_schema(conn)
}

pub fn get_catalogs(conn: &Connection) -> RhResult<Vec<CatalogItem>> {
    let mut stmt = conn.prepare(
        "SELECT id, catalog_key, code, label, sort_order, active
         FROM catalogs ORDER BY catalog_key ASC, sort_order ASC, label ASC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(CatalogItem {
                id: r.get(0)?,
                catalog_key: r.get(1)?,
                code: r.get(2)?,
                label: r.get(3)?,
                sort_order: r.get(4)?,
                active: r.get::<_, i64>(5)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn save_catalog_item(
    conn: &Connection,
    actor: &UserAccount,
    item: CatalogItem,
) -> RhResult<Vec<CatalogItem>> {
    require_admin(actor)?;
    if item.label.trim().is_empty() {
        let msg = "El nombre del elemento de catálogo es obligatorio.";
        return Err(RhError::Validation(msg.into()));
    }
    let id = if item.id.trim().is_empty() {
        format!("cat-{}", Uuid::new_v4())
    } else {
        item.id.trim().to_string()
    };
    let code = if item.code.trim().is_empty() {
        item.label
            .trim()
            .chars()
            .take(4)
            .collect::<String>()
            .to_uppercase()
    } else {
        item.code.trim().to_string()
    };

    conn.execute(
        "INSERT INTO catalogs (id, catalog_key, code, label, sort_order, active)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(id) DO UPDATE SET
            catalog_key = excluded.catalog_key,
            code = excluded.code,
            label = excluded.label,
            sort_order = excluded.sort_order,
            active = excluded.active",
        params![
            id,
            item.catalog_key.trim(),
            code,
            item.label.trim(),
            item.sort_order,
            item.active as i64
        ],
    )
    .map_err(|e| RhError::Conflict(format!("No se pudo guardar en catálogo: {e}")))?;

    get_catalogs(conn)
}

pub fn delete_catalog_item(
    conn: &Connection,
    actor: &UserAccount,
    id: &str,
) -> RhResult<Vec<CatalogItem>> {
    require_admin(actor)?;
    let meta: Option<(String, String, String)> = conn
        .query_row(
            "SELECT catalog_key, code, label FROM catalogs WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    let Some((catalog_key, code, label)) = meta else {
        let msg = format!("Elemento de catálogo '{id}' no encontrado.");
        return Err(RhError::NotFound(msg));
    };

    let usage: i64 = match catalog_key.as_str() {
        "estamentos" => conn.query_row(
            "SELECT COUNT(*) FROM workers WHERE estamento = ?1",
            params![label],
            |r| r.get(0),
        )?,
        "categorias" => conn.query_row(
            "SELECT COUNT(*) FROM workers WHERE categoria = ?1 OR categoria = ?2",
            params![code, label],
            |r| r.get(0),
        )?,
        "vinculos" => conn.query_row(
            "SELECT COUNT(*) FROM workers WHERE vinculo = ?1",
            params![label],
            |r| r.get(0),
        )?,
        "cargos" => conn.query_row(
            "SELECT COUNT(*) FROM workers WHERE cargo = ?1",
            params![label],
            |r| r.get(0),
        )?,
        "grupos" => conn.query_row(
            "SELECT COUNT(*) FROM workers WHERE grupo = ?1 OR grupo = ?2",
            params![code, label],
            |r| r.get(0),
        )?,
        _ => 0,
    };

    if usage > 0 {
        let msg = format!(
            "No se puede eliminar '{label}' porque está en uso por {usage} trabajador(es). \
             Desactívelo en su lugar."
        );
        return Err(RhError::Conflict(msg));
    }

    conn.execute("DELETE FROM catalogs WHERE id = ?1", params![id])?;
    get_catalogs(conn)
}

pub fn get_salary_scales(conn: &Connection) -> RhResult<Vec<SalaryScale>> {
    let mut stmt = conn.prepare(
        "SELECT grupo, salario_escala_cents, description, sort_order, effective_from
         FROM salary_scales ORDER BY sort_order ASC, grupo ASC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(SalaryScale {
                grupo: r.get(0)?,
                salario_escala_cents: MoneyCents(r.get(1)?),
                description: r.get(2)?,
                sort_order: r.get(3)?,
                effective_from: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn save_salary_scale(
    conn: &Connection,
    actor: &UserAccount,
    scale: SalaryScale,
) -> RhResult<Vec<SalaryScale>> {
    require_admin(actor)?;
    let grupo = scale.grupo.trim().to_uppercase();
    if grupo.is_empty() {
        let msg = "El grupo escala es obligatorio.";
        return Err(RhError::Validation(msg.into()));
    }
    if scale.salario_escala_cents.0 < 0 {
        let msg = "El salario escala no puede ser negativo.";
        return Err(RhError::Validation(msg.into()));
    }
    if let Some(eff) = scale
        .effective_from
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        validate_period(eff)?;
    }

    conn.execute(
        "INSERT INTO salary_scales (
            grupo, salario_escala_cents, description, sort_order, effective_from
         ) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(grupo) DO UPDATE SET
            salario_escala_cents = excluded.salario_escala_cents,
            description = excluded.description,
            sort_order = excluded.sort_order,
            effective_from = excluded.effective_from",
        params![
            grupo,
            scale.salario_escala_cents.0,
            scale.description.trim(),
            scale.sort_order,
            scale.effective_from
        ],
    )?;

    get_salary_scales(conn)
}

/// Recalcula salario escala SOLO en meses abiertos; nunca reescribe meses cerrados.
/// Respeta `effective_from` (YYYY-MM) si la escala tiene vigencia configurada.
pub fn apply_salary_scales_to_open_months(
    conn: &mut Connection,
    actor: &UserAccount,
) -> RhResult<usize> {
    require_admin(actor)?;
    let tx = conn.transaction()?;

    let mut scales: HashMap<String, (i64, Option<String>)> = HashMap::new();
    let sql = "SELECT grupo, salario_escala_cents, effective_from FROM salary_scales";
    let mut s_stmt = tx.prepare(sql)?;
    for row in s_stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })? {
        let (g, c, eff) = row?;
        scales.insert(g, (c, eff));
    }
    drop(s_stmt);

    let mut w_stmt = tx.prepare(
        "SELECT w.id, w.grupo, w.fields_json, m.period
         FROM workers w
         INNER JOIN months m ON m.month_id = w.month_id
         WHERE m.closed = 0",
    )?;
    let targets = w_stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(w_stmt);

    let mut sum_keys = Vec::new();
    let mut k_stmt = tx.prepare(
        "SELECT key FROM schema_columns WHERE sums_to_total = 1 AND field_type = 'money'",
    )?;
    for row in k_stmt.query_map([], |r| r.get::<_, String>(0))? {
        sum_keys.push(row?);
    }
    drop(k_stmt);

    let mut updated = 0_usize;
    let now = Utc::now().to_rfc3339();
    for (id, grupo, fjson, period) in targets {
        if let Some((new_scale, eff_from)) = scales.get(&grupo) {
            if let Some(eff) = eff_from.as_deref().filter(|s| !s.trim().is_empty()) {
                if period.as_str() < eff {
                    continue;
                }
            }
            let mut fields: BTreeMap<String, serde_json::Value> =
                serde_json::from_str(&fjson).unwrap_or_default();
            fields.insert("sal_escala".to_string(), serde_json::json!(new_scale));
            let total_cents: i64 = sum_keys
                .iter()
                .filter_map(|k| fields.get(k).and_then(|v| v.as_i64()))
                .sum();
            let fjson = serde_json::to_string(&fields)?;
            tx.execute(
                "UPDATE workers
                 SET fields_json = ?1, calculated_total_cents = ?2, updated_at = ?3
                 WHERE id = ?4",
                params![fjson, total_cents, now, id],
            )?;
            updated += 1;
        }
    }

    tx.commit()?;
    Ok(updated)
}

fn load_month_workers(conn: &Connection, month_id: &str) -> RhResult<Vec<WorkerRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, month_id, row_order, estamento, nombre, categoria, grupo, ci, plaza, cargo,
                vinculo, plaza_ocupada, en_mision, excel_total_cents, fields_json,
                calculated_total_cents, updated_at
         FROM workers
         WHERE month_id = ?1
         ORDER BY row_order ASC, nombre ASC",
    )?;
    let rows = stmt
        .query_map(params![month_id], |r| {
            let fjson: String = r.get(14)?;
            let fields: BTreeMap<String, serde_json::Value> =
                serde_json::from_str(&fjson).unwrap_or_default();
            Ok(WorkerRecord {
                id: r.get(0)?,
                month_id: r.get(1)?,
                row_order: r.get(2)?,
                estamento: r.get(3)?,
                nombre: r.get(4)?,
                categoria: r.get(5)?,
                grupo: r.get(6)?,
                ci: r.get(7)?,
                plaza: r.get(8)?,
                cargo: r.get(9)?,
                vinculo: r.get(10)?,
                plaza_ocupada: r.get::<_, i64>(11)? != 0,
                en_mision: r.get::<_, i64>(12)? != 0,
                excel_total_cents: r.get::<_, Option<i64>>(13)?.map(MoneyCents),
                fields,
                calculated_total_cents: MoneyCents(r.get(15)?),
                updated_at: r.get(16)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

struct ActiveFilters<'a> {
    search_q: &'a str,
    estamentos: &'a [String],
    vinculos: &'a [String],
    grupos: &'a [String],
    cargos: &'a [String],
    plazas: &'a [String],
    plaza_ocupada: Option<bool>,
}

fn worker_matches_filters(w: &WorkerRecord, f: &ActiveFilters<'_>) -> bool {
    if let Some(occ) = f.plaza_ocupada {
        if w.plaza_ocupada != occ {
            return false;
        }
    }
    if !f.estamentos.is_empty() && !f.estamentos.contains(&w.estamento) {
        return false;
    }
    if !f.vinculos.is_empty() && !f.vinculos.contains(&w.vinculo) {
        return false;
    }
    if !f.grupos.is_empty() && !f.grupos.contains(&w.grupo) {
        return false;
    }
    if !f.cargos.is_empty() && !f.cargos.contains(&w.cargo) {
        return false;
    }
    if !f.plazas.is_empty() && !f.plazas.contains(&w.plaza) {
        return false;
    }
    if !f.search_q.is_empty() {
        let base_match = format!(
            "{} {} {} {} {} {} {} {}",
            w.nombre, w.ci, w.plaza, w.cargo, w.estamento, w.grupo, w.vinculo, w.categoria
        )
        .to_lowercase()
        .contains(f.search_q);
        if base_match {
            return true;
        }
        let field_match = w.fields.values().any(|v| match v {
            serde_json::Value::Null => false,
            serde_json::Value::String(s) => s.to_lowercase().contains(f.search_q),
            serde_json::Value::Bool(b) => {
                let txt = if *b { "si sí true" } else { "no false" };
                txt.contains(f.search_q)
            }
            other => other.to_string().to_lowercase().contains(f.search_q),
        });
        if !field_match {
            return false;
        }
    }
    true
}

fn compute_group_summaries(workers: &[WorkerRecord], group_by: &str) -> Vec<GroupSummary> {
    if group_by == "none" {
        return Vec::new();
    }
    let mut map: BTreeMap<String, GroupSummary> = BTreeMap::new();
    for w in workers {
        let raw_key = match group_by {
            "categoria" => w.categoria.as_str(),
            "grupo" => w.grupo.as_str(),
            "cargo" => w.cargo.as_str(),
            "vinculo" => w.vinculo.as_str(),
            "plaza" => w.plaza.as_str(),
            _ => w.estamento.as_str(),
        };
        let key = if raw_key.trim().is_empty() {
            "Sin clasificar".to_string()
        } else {
            raw_key.to_string()
        };
        let entry = map.entry(key.clone()).or_insert_with(|| GroupSummary {
            group_key: key.clone(),
            label: key,
            count: 0,
            occupied_count: 0,
            vacant_count: 0,
            mision_count: 0,
            pluriempleo_count: 0,
            total_cents: MoneyCents::ZERO,
        });
        entry.count += 1;
        if w.plaza_ocupada {
            entry.occupied_count += 1;
        } else {
            entry.vacant_count += 1;
        }
        if w.en_mision || w.vinculo == "Misión" {
            entry.mision_count += 1;
        }
        if w.vinculo == "Pluriempleo" {
            entry.pluriempleo_count += 1;
        }
        entry.total_cents = entry.total_cents + w.calculated_total_cents;
    }
    map.into_values().collect()
}

pub fn list_workers_paginated(conn: &Connection, query: WorkerQuery) -> RhResult<WorkerPageResult> {
    if query.month_id.trim().is_empty() {
        return Ok(WorkerPageResult {
            items: Vec::new(),
            total_count: 0,
            filtered_count: 0,
            grand_total_cents: MoneyCents::ZERO,
            group_summaries: Vec::new(),
            page: 1,
            page_size: query.page_size.unwrap_or(500),
        });
    }
    let all = load_month_workers(conn, &query.month_id)?;
    let total_count = all.len();
    let search_q = query.search.unwrap_or_default().trim().to_lowercase();
    let est_filter = query.estamentos.unwrap_or_default();
    let vin_filter = query.vinculos.unwrap_or_default();
    let grp_filter = query.grupos.unwrap_or_default();
    let crg_filter = query.cargos.unwrap_or_default();
    let plz_filter = query.plazas.unwrap_or_default();
    let filters = ActiveFilters {
        search_q: &search_q,
        estamentos: &est_filter,
        vinculos: &vin_filter,
        grupos: &grp_filter,
        cargos: &crg_filter,
        plazas: &plz_filter,
        plaza_ocupada: query.plaza_ocupada,
    };

    let filtered: Vec<WorkerRecord> = all
        .into_iter()
        .filter(|w| worker_matches_filters(w, &filters))
        .collect();

    let filtered_count = filtered.len();
    let grand_total_cents = filtered
        .iter()
        .fold(MoneyCents::ZERO, |acc, w| acc + w.calculated_total_cents);
    let group_by = query.group_by.as_deref().unwrap_or("estamento");
    let group_summaries = compute_group_summaries(&filtered, group_by);

    let page_size = query.page_size.unwrap_or(5000).clamp(1, 10_000);
    let page = query.page.unwrap_or(1).max(1);
    let start = (page - 1).saturating_mul(page_size);
    let items = if start >= filtered_count {
        Vec::new()
    } else {
        filtered.into_iter().skip(start).take(page_size).collect()
    };

    Ok(WorkerPageResult {
        items,
        total_count,
        filtered_count,
        grand_total_cents,
        group_summaries,
        page,
        page_size,
    })
}

fn is_base_schema_key(key: &str) -> bool {
    matches!(
        key,
        "nombre"
            | "categoria"
            | "grupo"
            | "ci"
            | "cargo"
            | "estamento"
            | "vinculo"
            | "plaza"
            | "total_calculado"
    )
}

fn validate_and_normalize_dynamic_fields(
    schema: &[SchemaColumn],
    fields: &mut BTreeMap<String, serde_json::Value>,
) -> RhResult<()> {
    for col in schema {
        if is_base_schema_key(&col.key) || col.field_type == FieldType::Calculated {
            continue;
        }
        let val = fields.get(&col.key).cloned();
        let is_empty = match &val {
            None | Some(serde_json::Value::Null) => true,
            Some(serde_json::Value::String(s)) => s.trim().is_empty(),
            _ => false,
        };
        if col.required && is_empty {
            let msg = format!("El campo '{}' es obligatorio.", col.label);
            return Err(RhError::Validation(msg));
        }
        if is_empty {
            if col.field_type == FieldType::Money {
                fields.insert(col.key.clone(), serde_json::json!(0_i64));
            }
            continue;
        }

        let raw = val.unwrap_or(serde_json::Value::Null);
        match col.field_type {
            FieldType::Money => {
                let cents = match raw {
                    serde_json::Value::Number(n) => {
                        if let Some(i) = n.as_i64() {
                            i
                        } else {
                            let msg = format!(
                                "El campo monetario '{}' debe expresarse en centavos enteros.",
                                col.label
                            );
                            return Err(RhError::Validation(msg));
                        }
                    }
                    serde_json::Value::String(s) => s.trim().parse::<i64>().map_err(|_| {
                        RhError::Validation(format!(
                            "Valor monetario inválido en '{}': '{s}'.",
                            col.label
                        ))
                    })?,
                    _ => {
                        let msg = format!("Valor monetario inválido en '{}'.", col.label);
                        return Err(RhError::Validation(msg));
                    }
                };
                fields.insert(col.key.clone(), serde_json::json!(cents));
            }
            FieldType::Integer => {
                let int_val = match raw {
                    serde_json::Value::Number(n) => n.as_i64().ok_or_else(|| {
                        RhError::Validation(format!("'{}' debe ser un número entero.", col.label))
                    })?,
                    serde_json::Value::String(s) => s.trim().parse::<i64>().map_err(|_| {
                        RhError::Validation(format!(
                            "Valor entero inválido en '{}': '{s}'.",
                            col.label
                        ))
                    })?,
                    _ => {
                        let msg = format!("'{}' debe ser un número entero.", col.label);
                        return Err(RhError::Validation(msg));
                    }
                };
                fields.insert(col.key.clone(), serde_json::json!(int_val));
            }
            FieldType::DecimalPercent => {
                let dec_val = match raw {
                    serde_json::Value::Number(n) => n.as_f64().ok_or_else(|| {
                        RhError::Validation(format!("'{}' debe ser un decimal válido.", col.label))
                    })?,
                    serde_json::Value::String(s) => {
                        s.trim().replace(',', ".").parse::<f64>().map_err(|_| {
                            RhError::Validation(format!(
                                "Valor decimal inválido en '{}': '{s}'.",
                                col.label
                            ))
                        })?
                    }
                    _ => {
                        let msg = format!("'{}' debe ser un decimal válido.", col.label);
                        return Err(RhError::Validation(msg));
                    }
                };
                if !dec_val.is_finite() {
                    let msg = format!("'{}' debe ser un número finito.", col.label);
                    return Err(RhError::Validation(msg));
                }
                fields.insert(col.key.clone(), serde_json::json!(dec_val));
            }
            FieldType::Boolean => {
                let b_val = match raw {
                    serde_json::Value::Bool(b) => b,
                    serde_json::Value::Number(n) => match n.as_i64() {
                        Some(1) => true,
                        Some(0) => false,
                        _ => {
                            let msg = format!("'{}' debe ser Sí/No.", col.label);
                            return Err(RhError::Validation(msg));
                        }
                    },
                    serde_json::Value::String(s) => {
                        let norm = s.trim().to_lowercase();
                        match norm.as_str() {
                            "si" | "sí" | "true" | "1" | "x" => true,
                            "no" | "false" | "0" => false,
                            _ => {
                                let msg = format!(
                                    "Valor booleano inválido en '{}': '{s}'.",
                                    col.label
                                );
                                return Err(RhError::Validation(msg));
                            }
                        }
                    }
                    _ => {
                        let msg = format!("'{}' debe ser Sí/No.", col.label);
                        return Err(RhError::Validation(msg));
                    }
                };
                fields.insert(col.key.clone(), serde_json::json!(b_val));
            }
            FieldType::Date => {
                let s = raw.as_str().map(str::trim).ok_or_else(|| {
                    RhError::Validation(format!("'{}' debe ser fecha AAAA-MM-DD.", col.label))
                })?;
                if NaiveDate::parse_from_str(s, "%Y-%m-%d").is_err() {
                    let msg = format!(
                        "Fecha inválida en '{}' ('{s}'). Use formato AAAA-MM-DD.",
                        col.label
                    );
                    return Err(RhError::Validation(msg));
                }
                fields.insert(col.key.clone(), serde_json::json!(s));
            }
            FieldType::Ci11 => {
                let s = raw.as_str().map(str::trim).ok_or_else(|| {
                    RhError::Validation(format!("'{}' debe ser un CI de 11 dígitos.", col.label))
                })?;
                let parsed = Ci11::parse(s)?.into_inner();
                fields.insert(col.key.clone(), serde_json::json!(parsed));
            }
            FieldType::Text | FieldType::LongText | FieldType::Catalog => {
                if let serde_json::Value::String(s) = raw {
                    fields.insert(col.key.clone(), serde_json::json!(s.trim()));
                }
            }
            FieldType::Calculated => {}
        }
    }
    Ok(())
}

pub fn save_worker(
    conn: &mut Connection,
    actor: &UserAccount,
    mut worker: WorkerRecord,
) -> RhResult<WorkerRecord> {
    require_admin(actor)?;
    let month = get_month(conn, &worker.month_id)?;
    if month.closed {
        return Err(RhError::MonthClosed(month.label));
    }

    worker.nombre = worker.nombre.trim().to_string();
    worker.categoria = worker.categoria.trim().to_string();
    let (grupo_norm, _) = normalize_grupo(&worker.grupo);
    worker.grupo = grupo_norm;
    worker.estamento = worker.estamento.trim().to_string();
    worker.cargo = worker.cargo.trim().to_string();
    worker.vinculo = if worker.vinculo.trim().is_empty() {
        "Plantilla".to_string()
    } else {
        worker.vinculo.trim().to_string()
    };
    worker.plaza = if worker.plaza.trim().is_empty() {
        if worker.vinculo == "Pluriempleo" {
            "Pluriempleo".to_string()
        } else {
            "Plantilla".to_string()
        }
    } else {
        worker.plaza.trim().to_string()
    };

    if worker.nombre.len() < 2 {
        let msg = "El nombre del trabajador es obligatorio.";
        return Err(RhError::Validation(msg.into()));
    }
    if worker.categoria.is_empty()
        || worker.grupo.is_empty()
        || worker.estamento.is_empty()
        || worker.cargo.is_empty()
    {
        let msg = "Categoría, grupo, estamento y cargo son obligatorios.";
        return Err(RhError::Validation(msg.into()));
    }

    let ci11 = Ci11::parse(&worker.ci)?.into_inner();
    worker.ci = ci11;
    worker.en_mision = worker.en_mision || worker.vinculo == "Misión";

    let is_new = worker.id.trim().is_empty();
    if is_new {
        worker.id = Uuid::new_v4().to_string();
    }

    // Validación explícita de unicidad compuesta (month_id, ci, plaza):
    // permite el mismo CI en plazas distintas (pluriempleo), pero rechaza duplicado exacto.
    let dup: Option<String> = conn
        .query_row(
            "SELECT nombre FROM workers
             WHERE month_id = ?1 AND ci = ?2 AND plaza = ?3 AND id != ?4",
            params![worker.month_id, worker.ci, worker.plaza, worker.id],
            |r| r.get(0),
        )
        .ok();
    if let Some(existing_name) = dup {
        let msg = format!(
            "Ya existe un registro con CI {} en la plaza '{}' ({existing_name}). Use otra plaza.",
            worker.ci, worker.plaza
        );
        return Err(RhError::Conflict(msg));
    }

    let schema = get_schema(conn)?;

    // Al editar un trabajador, conserva campos dinámicos previos no enviados por el formulario
    // para evitar borrados accidentales.
    if !is_new {
        let prev_json: Option<String> = conn
            .query_row(
                "SELECT fields_json FROM workers WHERE id = ?1",
                params![worker.id],
                |r| r.get(0),
            )
            .ok();
        if let Some(json_str) = prev_json {
            if let Ok(prev_map) =
                serde_json::from_str::<BTreeMap<String, serde_json::Value>>(&json_str)
            {
                for (k, v) in prev_map {
                    worker.fields.entry(k).or_insert(v);
                }
            }
        }
    }

    validate_and_normalize_dynamic_fields(&schema, &mut worker.fields)?;

    let total_cents: i64 = schema
        .iter()
        .filter(|c| c.sums_to_total && c.field_type == FieldType::Money)
        .filter_map(|c| worker.fields.get(&c.key).and_then(|v| v.as_i64()))
        .sum();
    worker.calculated_total_cents = MoneyCents(total_cents);
    worker.updated_at = Utc::now().to_rfc3339();

    if worker.row_order <= 0 {
        let max_order: i64 = conn.query_row(
            "SELECT COALESCE(MAX(row_order), 0) FROM workers WHERE month_id = ?1",
            params![worker.month_id],
            |r| r.get(0),
        )?;
        worker.row_order = max_order + 1;
    }

    let fields_json = serde_json::to_string(&worker.fields)?;
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO workers (
            id, month_id, row_order, estamento, nombre, categoria, grupo, ci, plaza, cargo,
            vinculo, plaza_ocupada, en_mision, excel_total_cents, fields_json,
            calculated_total_cents, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
        ON CONFLICT(id) DO UPDATE SET
            row_order = excluded.row_order,
            estamento = excluded.estamento,
            nombre = excluded.nombre,
            categoria = excluded.categoria,
            grupo = excluded.grupo,
            ci = excluded.ci,
            plaza = excluded.plaza,
            cargo = excluded.cargo,
            vinculo = excluded.vinculo,
            plaza_ocupada = excluded.plaza_ocupada,
            en_mision = excluded.en_mision,
            excel_total_cents = excluded.excel_total_cents,
            fields_json = excluded.fields_json,
            calculated_total_cents = excluded.calculated_total_cents,
            updated_at = excluded.updated_at",
        params![
            worker.id,
            worker.month_id,
            worker.row_order,
            worker.estamento,
            worker.nombre,
            worker.categoria,
            worker.grupo,
            worker.ci,
            worker.plaza,
            worker.cargo,
            worker.vinculo,
            worker.plaza_ocupada as i64,
            worker.en_mision as i64,
            worker.excel_total_cents.map(|m| m.0),
            fields_json,
            worker.calculated_total_cents.0,
            worker.updated_at
        ],
    )?;
    tx.commit()?;
    Ok(worker)
}

pub fn delete_workers(
    conn: &mut Connection,
    actor: &UserAccount,
    month_id: &str,
    ids: &[String],
) -> RhResult<usize> {
    require_admin(actor)?;
    let month = get_month(conn, month_id)?;
    if month.closed {
        return Err(RhError::MonthClosed(month.label));
    }
    if ids.is_empty() {
        return Ok(0);
    }

    let tx = conn.transaction()?;
    let mut removed = 0_usize;
    for id in ids {
        tx.execute(
            "DELETE FROM audit_items WHERE month_id = ?1 AND worker_id = ?2",
            params![month_id, id],
        )?;
        removed += tx.execute(
            "DELETE FROM workers WHERE month_id = ?1 AND id = ?2",
            params![month_id, id],
        )?;
    }
    tx.commit()?;
    Ok(removed)
}

pub fn get_dashboard_widgets(conn: &Connection) -> RhResult<Vec<DashboardWidget>> {
    let mut stmt = conn.prepare(
        "SELECT id, kind, title, subtitle, metric, column_key, group_by, chart_type,
                sort_order, filter_key, filter_value
         FROM dashboard_widgets ORDER BY sort_order ASC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(DashboardWidget {
                id: r.get(0)?,
                kind: r.get(1)?,
                title: r.get(2)?,
                subtitle: r.get(3)?,
                metric: r.get(4)?,
                column_key: r.get(5)?,
                group_by: r.get(6)?,
                chart_type: r.get(7)?,
                sort_order: r.get(8)?,
                filter_key: r.get(9)?,
                filter_value: r.get(10)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn save_dashboard_widgets(
    conn: &mut Connection,
    actor: &UserAccount,
    widgets: Vec<DashboardWidget>,
) -> RhResult<Vec<DashboardWidget>> {
    require_admin(actor)?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM dashboard_widgets", [])?;
    for (idx, w) in widgets.iter().enumerate() {
        let ord = ((idx + 1) * 10) as i64;
        tx.execute(
            "INSERT INTO dashboard_widgets (
                id, kind, title, subtitle, metric, column_key, group_by, chart_type,
                sort_order, filter_key, filter_value
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                w.id,
                w.kind,
                w.title,
                w.subtitle,
                w.metric,
                w.column_key,
                w.group_by,
                w.chart_type,
                ord,
                w.filter_key,
                w.filter_value
            ],
        )?;
    }
    tx.commit()?;
    get_dashboard_widgets(conn)
}

fn eval_metric_for_slice(widget: &DashboardWidget, workers: &[&WorkerRecord]) -> i64 {
    match widget.metric.as_str() {
        "count" => workers.len() as i64,
        "vacantes" => workers.iter().filter(|w| !w.plaza_ocupada).count() as i64,
        "pluriempleo" => workers
            .iter()
            .filter(|w| w.vinculo == "Pluriempleo")
            .count() as i64,
        "mision" => workers
            .iter()
            .filter(|w| w.en_mision || w.vinculo == "Misión")
            .count() as i64,
        "sum" => workers
            .iter()
            .map(|w| {
                if widget.column_key == "total_calculado" {
                    w.calculated_total_cents.0
                } else {
                    w.fields
                        .get(&widget.column_key)
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0)
                }
            })
            .sum(),
        "avg" => {
            if workers.is_empty() {
                0
            } else {
                let sum: i64 = workers
                    .iter()
                    .map(|w| {
                        if widget.column_key == "total_calculado" {
                            w.calculated_total_cents.0
                        } else {
                            w.fields
                                .get(&widget.column_key)
                                .and_then(|v| v.as_i64())
                                .unwrap_or(0)
                        }
                    })
                    .sum();
                sum / (workers.len() as i64)
            }
        }
        _ => 0,
    }
}

pub fn compute_dashboard_summary(
    conn: &Connection,
    month_id: &str,
    filter: Option<DashboardFilter>,
) -> RhResult<DashboardSummaryResponse> {
    let widgets = get_dashboard_widgets(conn)?;
    let all_workers = if month_id.trim().is_empty() {
        Vec::new()
    } else {
        load_month_workers(conn, month_id)?
    };
    let total_worker_count = all_workers.len();

    let f_val = filter.unwrap_or_default();
    let search_q = f_val.search.unwrap_or_default().trim().to_lowercase();
    let est_filter = f_val.estamentos.unwrap_or_default();
    let vin_filter = f_val.vinculos.unwrap_or_default();
    let grp_filter = f_val.grupos.unwrap_or_default();
    let crg_filter = f_val.cargos.unwrap_or_default();
    let plz_filter = f_val.plazas.unwrap_or_default();
    let active_filters = ActiveFilters {
        search_q: &search_q,
        estamentos: &est_filter,
        vinculos: &vin_filter,
        grupos: &grp_filter,
        cargos: &crg_filter,
        plazas: &plz_filter,
        plaza_ocupada: None,
    };

    let workers: Vec<WorkerRecord> = all_workers
        .into_iter()
        .filter(|w| worker_matches_filters(w, &active_filters))
        .collect();
    let refs: Vec<&WorkerRecord> = workers.iter().collect();

    let mut kpis = Vec::new();
    let mut charts = Vec::new();

    for w in &widgets {
        if w.kind == "kpi" {
            kpis.push(DashboardKpiValue {
                widget_id: w.id.clone(),
                value: eval_metric_for_slice(w, &refs),
            });
        } else if w.kind == "chart" {
            let group_key = w.group_by.as_deref().unwrap_or("estamento");
            let mut buckets: BTreeMap<String, Vec<&WorkerRecord>> = BTreeMap::new();
            for row in &refs {
                let key = match group_key {
                    "categoria" => row.categoria.as_str(),
                    "grupo" => row.grupo.as_str(),
                    "vinculo" => row.vinculo.as_str(),
                    "cargo" => row.cargo.as_str(),
                    "plaza" => row.plaza.as_str(),
                    _ => row.estamento.as_str(),
                };
                let clean = if key.trim().is_empty() {
                    "Sin clasificar".to_string()
                } else {
                    key.to_string()
                };
                buckets.entry(clean).or_default().push(*row);
            }
            let is_money = w.metric == "sum" || w.metric == "avg";
            let points = buckets
                .into_iter()
                .map(|(label, slice)| {
                    let raw = eval_metric_for_slice(w, &slice);
                    let value = if is_money {
                        (raw as f64) / 100.0
                    } else {
                        raw as f64
                    };
                    DashboardChartPoint {
                        label,
                        value,
                        raw_value: raw,
                    }
                })
                .collect();
            charts.push(DashboardChartData {
                widget_id: w.id.clone(),
                points,
            });
        }
    }

    Ok(DashboardSummaryResponse {
        month_id: month_id.to_string(),
        total_worker_count,
        worker_count: workers.len(),
        kpis,
        charts,
    })
}

pub fn compare_months_from_db(
    conn: &Connection,
    base_month_id: &str,
    target_month_id: &str,
) -> RhResult<ComparisonReport> {
    let base_workers = if base_month_id.trim().is_empty() {
        Vec::new()
    } else {
        load_month_workers(conn, base_month_id)?
    };
    let target_workers = if target_month_id.trim().is_empty() {
        Vec::new()
    } else {
        load_month_workers(conn, target_month_id)?
    };
    Ok(compare_months(
        base_month_id,
        target_month_id,
        &base_workers,
        &target_workers,
    ))
}

/// Genera informe comparativo entre dos meses reales: KPI, estamentos y movimientos persona+plaza.
pub fn compare_months(
    base_month_id: &str,
    target_month_id: &str,
    base_workers: &[WorkerRecord],
    target_workers: &[WorkerRecord],
) -> ComparisonReport {
    let mut est_map: BTreeMap<String, ComparisonEstamentoRow> = BTreeMap::new();
    let mut base_by_slot: HashMap<(&str, &str), &WorkerRecord> = HashMap::new();
    let mut target_by_slot: HashMap<(&str, &str), &WorkerRecord> = HashMap::new();

    let mut base_total = MoneyCents::ZERO;
    let mut target_total = MoneyCents::ZERO;

    for w in base_workers {
        base_total = base_total + w.calculated_total_cents;
        base_by_slot.insert((w.ci.as_str(), w.plaza.as_str()), w);
        let default_row = ComparisonEstamentoRow {
            estamento: w.estamento.clone(),
            base_count: 0,
            target_count: 0,
            delta_count: 0,
            base_total_cents: MoneyCents::ZERO,
            target_total_cents: MoneyCents::ZERO,
            delta_total_cents: MoneyCents::ZERO,
        };
        let entry = est_map.entry(w.estamento.clone()).or_insert(default_row);
        entry.base_count += 1;
        entry.base_total_cents = entry.base_total_cents + w.calculated_total_cents;
    }

    for w in target_workers {
        target_total = target_total + w.calculated_total_cents;
        target_by_slot.insert((w.ci.as_str(), w.plaza.as_str()), w);
        let default_row = ComparisonEstamentoRow {
            estamento: w.estamento.clone(),
            base_count: 0,
            target_count: 0,
            delta_count: 0,
            base_total_cents: MoneyCents::ZERO,
            target_total_cents: MoneyCents::ZERO,
            delta_total_cents: MoneyCents::ZERO,
        };
        let entry = est_map.entry(w.estamento.clone()).or_insert(default_row);
        entry.target_count += 1;
        entry.target_total_cents = entry.target_total_cents + w.calculated_total_cents;
    }

    let estamentos: Vec<ComparisonEstamentoRow> = est_map
        .into_values()
        .map(|mut e| {
            e.delta_count = e.target_count - e.base_count;
            e.delta_total_cents = e.target_total_cents - e.base_total_cents;
            e
        })
        .collect();

    let mut movements = Vec::new();
    for ((ci, plaza), tw) in &target_by_slot {
        match base_by_slot.get(&(*ci, *plaza)) {
            None => movements.push(ComparisonMovement {
                id: format!("mov-alta-{ci}-{plaza}"),
                ci: (*ci).to_string(),
                plaza: (*plaza).to_string(),
                nombre: tw.nombre.clone(),
                estamento: tw.estamento.clone(),
                kind: "alta".to_string(),
                detail: format!("Ingreso en {} ({})", tw.cargo, plaza),
                base_total_cents: MoneyCents::ZERO,
                target_total_cents: tw.calculated_total_cents,
                delta_cents: tw.calculated_total_cents,
            }),
            Some(bw) => {
                if bw.calculated_total_cents != tw.calculated_total_cents
                    || bw.cargo != tw.cargo
                    || bw.estamento != tw.estamento
                {
                    let delta = tw.calculated_total_cents - bw.calculated_total_cents;
                    movements.push(ComparisonMovement {
                        id: format!("mov-chg-{ci}-{plaza}"),
                        ci: (*ci).to_string(),
                        plaza: (*plaza).to_string(),
                        nombre: tw.nombre.clone(),
                        estamento: tw.estamento.clone(),
                        kind: "cambio".to_string(),
                        detail: format!(
                            "Cargo: {} → {} · Grupo: {} → {} ({})",
                            bw.cargo, tw.cargo, bw.grupo, tw.grupo, plaza
                        ),
                        base_total_cents: bw.calculated_total_cents,
                        target_total_cents: tw.calculated_total_cents,
                        delta_cents: delta,
                    });
                }
            }
        }
    }

    for ((ci, plaza), bw) in &base_by_slot {
        if !target_by_slot.contains_key(&(*ci, *plaza)) {
            movements.push(ComparisonMovement {
                id: format!("mov-baja-{ci}-{plaza}"),
                ci: (*ci).to_string(),
                plaza: (*plaza).to_string(),
                nombre: bw.nombre.clone(),
                estamento: bw.estamento.clone(),
                kind: "baja".to_string(),
                detail: format!("Baja desde {} ({})", bw.cargo, plaza),
                base_total_cents: bw.calculated_total_cents,
                target_total_cents: MoneyCents::ZERO,
                delta_cents: MoneyCents(-bw.calculated_total_cents.0),
            });
        }
    }

    ComparisonReport {
        base_month_id: base_month_id.to_string(),
        target_month_id: target_month_id.to_string(),
        base_count: base_workers.len() as i64,
        target_count: target_workers.len() as i64,
        base_total_cents: base_total,
        target_total_cents: target_total,
        estamentos,
        movements,
    }
}

pub fn ensure_danger_confirmation(
    actor: &UserAccount,
    expected_phrase: &str,
    typed_phrase: &str,
) -> RhResult<()> {
    if actor.role != Role::Admin {
        let msg = "Solo el Administrador puede ejecutar operaciones de Zona Peligrosa.";
        return Err(RhError::PermissionDenied(msg.into()));
    }
    if typed_phrase.trim() != expected_phrase {
        let msg = format!("Confirmación inválida. Debe escribir exactamente: {expected_phrase}");
        return Err(RhError::Validation(msg));
    }
    Ok(())
}
