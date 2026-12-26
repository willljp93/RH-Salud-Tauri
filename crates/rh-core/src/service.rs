use chrono::{NaiveDate, Utc};
use rusqlite::{params, Connection};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use uuid::Uuid;

use crate::auth::{record_auth_audit, require_admin};
use crate::ci::{normalize_grupo, validate_period, Ci11};
use crate::db::create_verified_backup;
use crate::error::{RhError, RhResult};
use crate::models::{
    ApprovedPosition, ApprovedPositionSummaryRow, ApprovedPositionsOverview, BackupInfo,
    CatalogItem, ComparisonEstamentoRow, ComparisonMovement, ComparisonReport, DashboardChartData,
    DashboardChartPoint, DashboardFilter, DashboardKpiValue, DashboardSummaryResponse,
    DashboardWidget, FieldType, GroupSummary, MonthRecord, SalaryScale, SchemaColumn, UserAccount,
    WindowStateConfig, WorkerPageResult, WorkerQuery, WorkerRecord,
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

    struct CopiedWorkerRow {
        row_order: i64,
        id_tarjeta: Option<i64>,
        estamento: String,
        nombre: String,
        categoria: String,
        grupo: String,
        ci: String,
        plaza: String,
        cargo: String,
        vinculo: String,
        plaza_ocupada: i64,
        en_mision: i64,
        es_cuadro: i64,
        certificado_medico: i64,
        licencia_maternidad: i64,
        fields_json: String,
        calculated_total_cents: i64,
    }

    let mut stmt = tx.prepare(
        "SELECT row_order, id_tarjeta, estamento, nombre, categoria, grupo, ci, plaza, cargo,
                vinculo, plaza_ocupada, en_mision, es_cuadro, certificado_medico,
                licencia_maternidad, fields_json, calculated_total_cents
         FROM workers WHERE month_id = ?1 ORDER BY row_order ASC",
    )?;
    let rows = stmt
        .query_map(params![source_month_id], |r| {
            Ok(CopiedWorkerRow {
                row_order: r.get(0)?,
                id_tarjeta: r.get(1)?,
                estamento: r.get(2)?,
                nombre: r.get(3)?,
                categoria: r.get(4)?,
                grupo: r.get(5)?,
                ci: r.get(6)?,
                plaza: r.get(7)?,
                cargo: r.get(8)?,
                vinculo: r.get(9)?,
                plaza_ocupada: r.get(10)?,
                en_mision: r.get(11)?,
                es_cuadro: r.get(12)?,
                certificado_medico: r.get(13)?,
                licencia_maternidad: r.get(14)?,
                fields_json: r.get(15)?,
                calculated_total_cents: r.get(16)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    let src_year = source.period.get(0..4).unwrap_or("2025");
    let dst_year = target_period.get(0..4).unwrap_or("2025");
    let same_year = src_year == dst_year;

    let mut used_dst_ids: HashSet<i64> = HashSet::new();
    let mut dst_by_slot: HashMap<(String, String), i64> = HashMap::new();
    if !same_year {
        let dst_like = format!("{dst_year}-%");
        let mut id_stmt = tx.prepare(
            "SELECT w.ci, w.plaza, w.id_tarjeta
             FROM workers w
             INNER JOIN months m ON m.month_id = w.month_id
             WHERE m.period LIKE ?1 AND w.id_tarjeta IS NOT NULL",
        )?;
        for row in id_stmt.query_map(params![dst_like], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })? {
            let (ci, plaza, cid) = row?;
            used_dst_ids.insert(cid);
            if !ci.trim().is_empty() {
                dst_by_slot.insert((ci.trim().to_string(), plaza.trim().to_string()), cid);
            }
        }
        drop(id_stmt);
    }
    let mut next_dst_id = used_dst_ids.iter().copied().max().unwrap_or(0) + 1;

    for w in rows {
        let target_card_id = if same_year {
            if w.plaza_ocupada != 0 {
                w.id_tarjeta
            } else {
                None
            }
        } else if w.plaza_ocupada == 0 {
            None
        } else {
            let ci_trim = w.ci.trim().to_string();
            let plaza_trim = w.plaza.trim().to_string();
            if !ci_trim.is_empty() {
                if let Some(&existing) = dst_by_slot.get(&(ci_trim.clone(), plaza_trim.clone())) {
                    Some(existing)
                } else {
                    while used_dst_ids.contains(&next_dst_id) {
                        next_dst_id += 1;
                    }
                    let cid = next_dst_id;
                    next_dst_id += 1;
                    used_dst_ids.insert(cid);
                    dst_by_slot.insert((ci_trim, plaza_trim), cid);
                    Some(cid)
                }
            } else {
                while used_dst_ids.contains(&next_dst_id) {
                    next_dst_id += 1;
                }
                let cid = next_dst_id;
                next_dst_id += 1;
                used_dst_ids.insert(cid);
                Some(cid)
            }
        };

        tx.execute(
            "INSERT INTO workers (
                id, month_id, row_order, id_tarjeta, estamento, nombre, categoria, grupo, ci,
                plaza, cargo, vinculo, plaza_ocupada, en_mision, es_cuadro,
                certificado_medico, licencia_maternidad, excel_total_cents, fields_json,
                calculated_total_cents, updated_at
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                NULL, ?18, ?19, ?20
            )",
            params![
                Uuid::new_v4().to_string(),
                new_month_id,
                w.row_order,
                target_card_id,
                w.estamento,
                w.nombre,
                w.categoria,
                w.grupo,
                w.ci,
                w.plaza,
                w.cargo,
                w.vinculo,
                w.plaza_ocupada,
                w.en_mision,
                w.es_cuadro,
                w.certificado_medico,
                w.licencia_maternidad,
                w.fields_json,
                w.calculated_total_cents,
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
    typed_confirmation: &str,
) -> RhResult<BackupInfo> {
    ensure_danger_confirmation(actor, "ELIMINAR MES", typed_confirmation)?;
    let month = get_month(conn, month_id)?;
    if month.closed {
        return Err(RhError::MonthClosed(month.label));
    }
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
    if month.closed {
        return Err(RhError::MonthClosed(month.label));
    }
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

    let widget_refs: i64 = conn.query_row(
        "SELECT COUNT(*) FROM dashboard_widgets
         WHERE column_key = ?1 OR filter_key = ?1 OR group_by = ?1",
        params![key],
        |r| r.get(0),
    )?;
    if widget_refs > 0 {
        let msg = format!(
            "No se puede eliminar la columna '{key}' porque la utilizan {widget_refs} widget(s) \
             del tablero."
        );
        return Err(RhError::Conflict(msg));
    }

    let mut closed_stmt = conn.prepare(
        "SELECT w.fields_json
         FROM workers w
         INNER JOIN months m ON m.month_id = w.month_id
         WHERE m.closed = 1",
    )?;
    let closed_jsons = closed_stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(closed_stmt);

    for fjson in closed_jsons {
        if let Ok(map) = serde_json::from_str::<BTreeMap<String, serde_json::Value>>(&fjson) {
            let has_val = match map.get(key) {
                None | Some(serde_json::Value::Null) => false,
                Some(serde_json::Value::String(s)) => !s.trim().is_empty(),
                Some(serde_json::Value::Number(n)) => n.as_i64() != Some(0),
                Some(_) => true,
            };
            if has_val {
                let msg = format!(
                    "No se puede eliminar '{key}' porque tiene valores registrados en meses cerrados."
                );
                return Err(RhError::Conflict(msg));
            }
        }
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
    conn: &mut Connection,
    actor: &UserAccount,
    item: CatalogItem,
) -> RhResult<Vec<CatalogItem>> {
    require_admin(actor)?;
    let cat_key = item.catalog_key.trim();
    let label = item.label.trim();
    if label.is_empty() {
        let msg = "El nombre del elemento de catálogo es obligatorio.";
        return Err(RhError::Validation(msg.into()));
    }
    if cat_key == "estamentos"
        && (label.eq_ignore_ascii_case("cuadros") || label.eq_ignore_ascii_case("cuadro"))
    {
        let msg = "'Cuadros' es un marcador sí/no y no puede registrarse como Área de catálogo.";
        return Err(RhError::Validation(msg.into()));
    }

    let id = if item.id.trim().is_empty() {
        format!("cat-{}", Uuid::new_v4())
    } else {
        item.id.trim().to_string()
    };
    let code = if item.code.trim().is_empty() {
        label.chars().take(4).collect::<String>().to_uppercase()
    } else {
        item.code.trim().to_string()
    };

    let existing: Option<(String, String, String)> = conn
        .query_row(
            "SELECT catalog_key, code, label FROM catalogs WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();

    if let Some((old_key, old_code, old_label)) = &existing {
        if old_key == cat_key && old_label != label {
            let closed_usage: i64 = match cat_key {
                "estamentos" => conn.query_row(
                    "SELECT COUNT(*) FROM workers w
                     INNER JOIN months m ON m.month_id = w.month_id
                     WHERE m.closed = 1 AND w.estamento = ?1",
                    params![old_label],
                    |r| r.get(0),
                )?,
                "cargos" => conn.query_row(
                    "SELECT COUNT(*) FROM workers w
                     INNER JOIN months m ON m.month_id = w.month_id
                     WHERE m.closed = 1 AND w.cargo = ?1",
                    params![old_label],
                    |r| r.get(0),
                )?,
                "vinculos" => conn.query_row(
                    "SELECT COUNT(*) FROM workers w
                     INNER JOIN months m ON m.month_id = w.month_id
                     WHERE m.closed = 1 AND w.vinculo = ?1",
                    params![old_label],
                    |r| r.get(0),
                )?,
                "categorias" => conn.query_row(
                    "SELECT COUNT(*) FROM workers w
                     INNER JOIN months m ON m.month_id = w.month_id
                     WHERE m.closed = 1 AND (w.categoria = ?1 OR w.categoria = ?2)",
                    params![old_code, old_label],
                    |r| r.get(0),
                )?,
                "grupos" => conn.query_row(
                    "SELECT COUNT(*) FROM workers w
                     INNER JOIN months m ON m.month_id = w.month_id
                     WHERE m.closed = 1 AND (w.grupo = ?1 OR w.grupo = ?2)",
                    params![old_code, old_label],
                    |r| r.get(0),
                )?,
                _ => 0,
            };
            if closed_usage > 0 {
                let msg = format!(
                    "No se puede renombrar '{old_label}' porque figura en {closed_usage} \
                     registro(s) de meses cerrados."
                );
                return Err(RhError::MonthClosed(msg));
            }
        }
    }

    let tx = conn.transaction()?;
    tx.execute(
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
            cat_key,
            code,
            label,
            item.sort_order,
            item.active as i64
        ],
    )
    .map_err(|e| RhError::Conflict(format!("No se pudo guardar en catálogo: {e}")))?;

    if let Some((old_key, old_code, old_label)) = existing {
        if old_key == cat_key && old_label != label {
            let now = Utc::now().to_rfc3339();
            match cat_key {
                "estamentos" => {
                    tx.execute(
                        "UPDATE workers SET estamento = ?1, updated_at = ?2
                         WHERE estamento = ?3
                           AND month_id IN (SELECT month_id FROM months WHERE closed = 0)",
                        params![label, now, old_label],
                    )?;
                    tx.execute(
                        "UPDATE approved_positions SET area_label = ?1, updated_at = ?2
                         WHERE area_label = ?3",
                        params![label, now, old_label],
                    )?;
                }
                "cargos" => {
                    tx.execute(
                        "UPDATE workers SET cargo = ?1, updated_at = ?2
                         WHERE cargo = ?3
                           AND month_id IN (SELECT month_id FROM months WHERE closed = 0)",
                        params![label, now, old_label],
                    )?;
                    tx.execute(
                        "UPDATE approved_positions SET cargo_label = ?1, updated_at = ?2
                         WHERE cargo_label = ?3",
                        params![label, now, old_label],
                    )?;
                }
                "vinculos" => {
                    tx.execute(
                        "UPDATE workers SET vinculo = ?1, updated_at = ?2
                         WHERE vinculo = ?3
                           AND month_id IN (SELECT month_id FROM months WHERE closed = 0)",
                        params![label, now, old_label],
                    )?;
                }
                "categorias" => {
                    tx.execute(
                        "UPDATE workers SET categoria = ?1, updated_at = ?2
                         WHERE categoria = ?3
                           AND month_id IN (SELECT month_id FROM months WHERE closed = 0)",
                        params![code, now, old_code],
                    )?;
                }
                "grupos" => {
                    tx.execute(
                        "UPDATE workers SET grupo = ?1, updated_at = ?2
                         WHERE grupo = ?3
                           AND month_id IN (SELECT month_id FROM months WHERE closed = 0)",
                        params![code, now, old_code],
                    )?;
                }
                _ => {}
            }
        }
    }

    tx.commit()?;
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

    let approved_usage: i64 = match catalog_key.as_str() {
        "estamentos" => conn.query_row(
            "SELECT COUNT(*) FROM approved_positions WHERE lower(trim(area_label)) = lower(?1)",
            params![label],
            |r| r.get(0),
        )?,
        "cargos" => conn.query_row(
            "SELECT COUNT(*) FROM approved_positions WHERE lower(trim(cargo_label)) = lower(?1)",
            params![label],
            |r| r.get(0),
        )?,
        _ => 0,
    };
    if approved_usage > 0 {
        let msg = format!(
            "No se puede eliminar '{label}' porque tiene {approved_usage} definición(es) en \
             Plazas aprobadas."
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

pub fn load_month_workers(conn: &Connection, month_id: &str) -> RhResult<Vec<WorkerRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, month_id, row_order, id_tarjeta, estamento, nombre, categoria, grupo, ci,
                plaza, cargo, vinculo, plaza_ocupada, en_mision, es_cuadro,
                certificado_medico, licencia_maternidad, excel_total_cents, fields_json,
                calculated_total_cents, updated_at
         FROM workers
         WHERE month_id = ?1
         ORDER BY row_order ASC, nombre ASC",
    )?;
    let rows = stmt
        .query_map(params![month_id], |r| {
            let fjson: String = r.get(18)?;
            let fields: BTreeMap<String, serde_json::Value> =
                serde_json::from_str(&fjson).unwrap_or_default();
            Ok(WorkerRecord {
                id: r.get(0)?,
                month_id: r.get(1)?,
                row_order: r.get(2)?,
                id_tarjeta: r.get(3)?,
                estamento: r.get(4)?,
                nombre: r.get(5)?,
                categoria: r.get(6)?,
                grupo: r.get(7)?,
                ci: r.get(8)?,
                plaza: r.get(9)?,
                cargo: r.get(10)?,
                vinculo: r.get(11)?,
                plaza_ocupada: r.get::<_, i64>(12)? != 0,
                en_mision: r.get::<_, i64>(13)? != 0,
                es_cuadro: r.get::<_, i64>(14)? != 0,
                certificado_medico: r.get::<_, i64>(15)? != 0,
                licencia_maternidad: r.get::<_, i64>(16)? != 0,
                excel_total_cents: r.get::<_, Option<i64>>(17)?.map(MoneyCents),
                fields,
                calculated_total_cents: MoneyCents(r.get(19)?),
                updated_at: r.get(20)?,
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
    include_vacantes: bool,
    solo_cuadros: bool,
}

fn worker_matches_filters(w: &WorkerRecord, f: &ActiveFilters<'_>) -> bool {
    if let Some(occ) = f.plaza_ocupada {
        if w.plaza_ocupada != occ {
            return false;
        }
    } else if !f.include_vacantes && !w.plaza_ocupada {
        return false;
    }
    if f.solo_cuadros && !w.es_cuadro {
        return false;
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
        let card_txt = w.id_tarjeta.map(|c| c.to_string()).unwrap_or_default();
        let base_match = format!(
            "{} {} {} {} {} {} {} {} {}",
            card_txt,
            w.nombre,
            w.ci,
            w.plaza,
            w.cargo,
            w.estamento,
            w.grupo,
            w.vinculo,
            w.categoria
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
            "estamento_con_cuadros" => {
                if w.es_cuadro {
                    "Cuadros"
                } else {
                    w.estamento.as_str()
                }
            }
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
            cuadro_count: 0,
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
        if w.es_cuadro {
            entry.cuadro_count += 1;
        }
        entry.total_cents = entry.total_cents + w.calculated_total_cents;
    }
    map.into_values().collect()
}

fn cmp_worker_by_column(a: &WorkerRecord, b: &WorkerRecord, col: &str) -> std::cmp::Ordering {
    match col {
        "id_tarjeta" => a
            .id_tarjeta
            .unwrap_or(i64::MAX)
            .cmp(&b.id_tarjeta.unwrap_or(i64::MAX)),
        "nombre" => a.nombre.to_lowercase().cmp(&b.nombre.to_lowercase()),
        "categoria" => a.categoria.to_lowercase().cmp(&b.categoria.to_lowercase()),
        "grupo" => a.grupo.to_lowercase().cmp(&b.grupo.to_lowercase()),
        "ci" => a.ci.cmp(&b.ci),
        "plaza" => a.plaza.to_lowercase().cmp(&b.plaza.to_lowercase()),
        "cargo" => a.cargo.to_lowercase().cmp(&b.cargo.to_lowercase()),
        "estamento" => a.estamento.to_lowercase().cmp(&b.estamento.to_lowercase()),
        "vinculo" => a.vinculo.to_lowercase().cmp(&b.vinculo.to_lowercase()),
        "es_cuadro" => a.es_cuadro.cmp(&b.es_cuadro),
        "plaza_ocupada" => a.plaza_ocupada.cmp(&b.plaza_ocupada),
        "en_mision" => a.en_mision.cmp(&b.en_mision),
        "certificado_medico" => a.certificado_medico.cmp(&b.certificado_medico),
        "licencia_maternidad" => a.licencia_maternidad.cmp(&b.licencia_maternidad),
        "total_calculado" => a.calculated_total_cents.0.cmp(&b.calculated_total_cents.0),
        other => match (a.fields.get(other), b.fields.get(other)) {
            (Some(serde_json::Value::Number(na)), Some(serde_json::Value::Number(nb))) => {
                if let (Some(ia), Some(ib)) = (na.as_i64(), nb.as_i64()) {
                    ia.cmp(&ib)
                } else {
                    let fa = na.as_f64().unwrap_or(0.0);
                    let fb = nb.as_f64().unwrap_or(0.0);
                    fa.total_cmp(&fb)
                }
            }
            (Some(serde_json::Value::Bool(ba)), Some(serde_json::Value::Bool(bb))) => ba.cmp(bb),
            (Some(va), Some(vb)) => {
                let sa = va
                    .as_str()
                    .map(|s| s.to_lowercase())
                    .unwrap_or_else(|| va.to_string());
                let sb = vb
                    .as_str()
                    .map(|s| s.to_lowercase())
                    .unwrap_or_else(|| vb.to_string());
                sa.cmp(&sb)
            }
            (None, Some(_)) => std::cmp::Ordering::Less,
            (Some(_), None) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        },
    }
}

pub fn list_workers_paginated(conn: &Connection, query: WorkerQuery) -> RhResult<WorkerPageResult> {
    if query.month_id.trim().is_empty() {
        return Ok(WorkerPageResult {
            items: Vec::new(),
            filtered_ids: Vec::new(),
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
        include_vacantes: query.include_vacantes.unwrap_or(true),
        solo_cuadros: query.solo_cuadros.unwrap_or(false),
    };

    let mut filtered: Vec<WorkerRecord> = all
        .into_iter()
        .filter(|w| worker_matches_filters(w, &filters))
        .collect();

    if let Some(sort_col) = query
        .sort_by
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let desc = query
            .sort_dir
            .as_deref()
            .is_some_and(|d| d.eq_ignore_ascii_case("desc"));
        filtered.sort_by(|a, b| {
            let ord = cmp_worker_by_column(a, b, sort_col);
            let ord = if desc { ord.reverse() } else { ord };
            ord.then_with(|| a.row_order.cmp(&b.row_order))
        });
    }

    let filtered_count = filtered.len();
    let filtered_ids: Vec<String> = filtered.iter().map(|w| w.id.clone()).collect();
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
        filtered_ids,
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
        "id_tarjeta"
            | "nombre"
            | "categoria"
            | "grupo"
            | "ci"
            | "cargo"
            | "estamento"
            | "es_cuadro"
            | "vinculo"
            | "plaza"
            | "certificado_medico"
            | "licencia_maternidad"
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
                                let msg =
                                    format!("Valor booleano inválido en '{}': '{s}'.", col.label);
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
    if !worker.plaza_ocupada && worker.nombre.is_empty() {
        worker.nombre = "Vacante".to_string();
    }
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
        let msg = "Categoría, grupo, área y cargo son obligatorios.";
        return Err(RhError::Validation(msg.into()));
    }

    let raw_ci = worker.ci.trim();
    if raw_ci.is_empty() {
        worker.ci = String::new();
    } else {
        worker.ci = Ci11::parse(raw_ci)?.into_inner();
    }

    worker.en_mision = worker.en_mision || worker.vinculo == "Misión";

    let is_new = worker.id.trim().is_empty();
    if is_new {
        worker.id = Uuid::new_v4().to_string();
    } else {
        let existing_mid: Option<String> = conn
            .query_row(
                "SELECT month_id FROM workers WHERE id = ?1",
                params![worker.id],
                |r| r.get(0),
            )
            .ok();
        if let Some(mid) = existing_mid {
            if mid != worker.month_id {
                let msg = "El trabajador pertenece a otro mes y no puede sobrescribirse aquí.";
                return Err(RhError::Conflict(msg.into()));
            }
        }
    }

    // Validación explícita de unicidad compuesta (month_id, ci, plaza) solo cuando CI no está vacío:
    // las plazas vacantes pueden compartir CI vacío sin colisión.
    if !worker.ci.is_empty() {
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
    }

    // Resolución y unicidad anual del ID de tarjeta RRHH (solo dígitos positivos).
    let year_str = month.period.get(0..4).unwrap_or("2025");
    let year_like = format!("{year_str}-%");
    if let Some(cid) = worker.id_tarjeta {
        if cid <= 0 {
            let msg = "El ID de tarjeta debe ser un número entero positivo.";
            return Err(RhError::Validation(msg.into()));
        }
        let same_month_dup: Option<String> = conn
            .query_row(
                "SELECT nombre FROM workers
                 WHERE month_id = ?1 AND id_tarjeta = ?2 AND id != ?3",
                params![worker.month_id, cid, worker.id],
                |r| r.get(0),
            )
            .ok();
        if let Some(other) = same_month_dup {
            let msg = format!("El ID de tarjeta #{cid} ya está asignado a '{other}' en este mes.");
            return Err(RhError::Conflict(msg));
        }
        let year_dup: Option<(String, String)> = conn
            .query_row(
                "SELECT w.nombre, m.period
                 FROM workers w
                 INNER JOIN months m ON m.month_id = w.month_id
                 WHERE m.period LIKE ?1 AND w.id_tarjeta = ?2 AND w.month_id != ?3
                   AND (w.ci != ?4 OR w.plaza != ?5 OR ?4 = '')
                 LIMIT 1",
                params![year_like, cid, worker.month_id, worker.ci, worker.plaza],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        if let Some((other_name, other_period)) = year_dup {
            let msg = format!(
                "El ID de tarjeta #{cid} ya pertenece en {year_str} a '{other_name}' ({other_period})."
            );
            return Err(RhError::Conflict(msg));
        }
    } else if worker.plaza_ocupada {
        let reused_id: Option<i64> = if !worker.ci.is_empty() {
            conn.query_row(
                "SELECT w.id_tarjeta
                 FROM workers w
                 INNER JOIN months m ON m.month_id = w.month_id
                 WHERE m.period LIKE ?1 AND w.ci = ?2 AND w.plaza = ?3
                   AND w.id_tarjeta IS NOT NULL
                 ORDER BY m.period DESC LIMIT 1",
                params![year_like, worker.ci, worker.plaza],
                |r| r.get(0),
            )
            .ok()
        } else {
            None
        };
        if let Some(existing_cid) = reused_id {
            worker.id_tarjeta = Some(existing_cid);
        } else {
            let next_cid: i64 = conn.query_row(
                "SELECT COALESCE(MAX(w.id_tarjeta), 0) + 1
                 FROM workers w
                 INNER JOIN months m ON m.month_id = w.month_id
                 WHERE m.period LIKE ?1",
                params![year_like],
                |r| r.get(0),
            )?;
            worker.id_tarjeta = Some(next_cid);
        }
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
            id, month_id, row_order, id_tarjeta, estamento, nombre, categoria, grupo, ci,
            plaza, cargo, vinculo, plaza_ocupada, en_mision, es_cuadro,
            certificado_medico, licencia_maternidad, excel_total_cents, fields_json,
            calculated_total_cents, updated_at
        ) VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10,
            ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21
        )
        ON CONFLICT(id) DO UPDATE SET
            row_order = excluded.row_order,
            id_tarjeta = excluded.id_tarjeta,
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
            es_cuadro = excluded.es_cuadro,
            certificado_medico = excluded.certificado_medico,
            licencia_maternidad = excluded.licencia_maternidad,
            excel_total_cents = excluded.excel_total_cents,
            fields_json = excluded.fields_json,
            calculated_total_cents = excluded.calculated_total_cents,
            updated_at = excluded.updated_at",
        params![
            worker.id,
            worker.month_id,
            worker.row_order,
            worker.id_tarjeta,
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
            worker.es_cuadro as i64,
            worker.certificado_medico as i64,
            worker.licencia_maternidad as i64,
            worker.excel_total_cents.map(|m| m.0),
            fields_json,
            worker.calculated_total_cents.0,
            worker.updated_at
        ],
    )?;
    tx.commit()?;
    Ok(worker)
}

/// Reajusta consecutivamente `1..N` los IDs de tarjeta de todos los meses abiertos del año
/// indicado, conservando el mismo ID para la misma pareja `(CI, plaza)` entre meses del año.
pub fn resequence_card_ids_for_year(
    conn: &mut Connection,
    actor: &UserAccount,
    year: i32,
) -> RhResult<usize> {
    require_admin(actor)?;
    if !(2000..=2100).contains(&year) {
        let msg = "El año debe estar comprendido entre 2000 y 2100.";
        return Err(RhError::Validation(msg.into()));
    }
    let year_like = format!("{year}-%");
    let tx = conn.transaction()?;

    let mut locked_ids: HashSet<i64> = HashSet::new();
    let mut assigned: HashMap<(String, String), i64> = HashMap::new();
    let mut c_stmt = tx.prepare(
        "SELECT w.ci, w.plaza, w.id_tarjeta
         FROM workers w
         INNER JOIN months m ON m.month_id = w.month_id
         WHERE m.period LIKE ?1 AND m.closed != 0 AND w.id_tarjeta IS NOT NULL",
    )?;
    for row in c_stmt.query_map(params![year_like], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })? {
        let (ci, plaza, cid) = row?;
        locked_ids.insert(cid);
        if !ci.trim().is_empty() {
            assigned.insert((ci.trim().to_string(), plaza.trim().to_string()), cid);
        }
    }
    drop(c_stmt);

    let mut stmt = tx.prepare(
        "SELECT w.id, w.ci, w.plaza, w.plaza_ocupada
         FROM workers w
         INNER JOIN months m ON m.month_id = w.month_id
         WHERE m.period LIKE ?1 AND m.closed = 0
         ORDER BY m.period ASC, w.estamento ASC, w.row_order ASC, w.nombre ASC",
    )?;
    let rows = stmt
        .query_map(params![year_like], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)? != 0,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    let mut used_in_run: HashSet<i64> = locked_ids.clone();
    let mut seq = 1_i64;
    let mut updated = 0_usize;
    let now = Utc::now().to_rfc3339();

    for (wid, ci, plaza, occupied) in rows {
        if !occupied {
            tx.execute(
                "UPDATE workers SET id_tarjeta = NULL, updated_at = ?1 WHERE id = ?2",
                params![now, wid],
            )?;
            continue;
        }
        let cid = if !ci.trim().is_empty() {
            let key = (ci.trim().to_string(), plaza.trim().to_string());
            if let Some(&existing) = assigned.get(&key) {
                existing
            } else {
                while used_in_run.contains(&seq) {
                    seq += 1;
                }
                let next = seq;
                seq += 1;
                used_in_run.insert(next);
                assigned.insert(key, next);
                next
            }
        } else {
            while used_in_run.contains(&seq) {
                seq += 1;
            }
            let next = seq;
            seq += 1;
            used_in_run.insert(next);
            next
        };
        tx.execute(
            "UPDATE workers SET id_tarjeta = ?1, updated_at = ?2 WHERE id = ?3",
            params![cid, now, wid],
        )?;
        updated += 1;
    }

    tx.commit()?;
    let detail = format!("Reajuste anual de IDs de tarjeta para {year} ({updated} filas).");
    record_auth_audit(
        conn,
        "card_ids_resequenced",
        &actor.username,
        Some(&actor.id),
        true,
        &detail,
    )?;
    Ok(updated)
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
        "count" => workers.iter().filter(|w| w.plaza_ocupada).count() as i64,
        "vacantes" => workers.iter().filter(|w| !w.plaza_ocupada).count() as i64,
        "pluriempleo" => workers
            .iter()
            .filter(|w| w.vinculo == "Pluriempleo")
            .count() as i64,
        "mision" => workers
            .iter()
            .filter(|w| w.en_mision || w.vinculo == "Misión")
            .count() as i64,
        "cuadros" => workers.iter().filter(|w| w.es_cuadro).count() as i64,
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
            let occupied: Vec<&&WorkerRecord> =
                workers.iter().filter(|w| w.plaza_ocupada).collect();
            if occupied.is_empty() {
                0
            } else {
                let sum: i64 = occupied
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
                sum / (occupied.len() as i64)
            }
        }
        _ => 0,
    }
}

fn worker_matches_widget_filter(w: &WorkerRecord, fk: &str, fv: &str) -> bool {
    let want = fv.trim().to_lowercase();
    if want.is_empty() {
        return true;
    }
    match fk.trim() {
        "estamento" | "area" => w.estamento.trim().to_lowercase() == want,
        "vinculo" => w.vinculo.trim().to_lowercase() == want,
        "grupo" => w.grupo.trim().to_lowercase() == want,
        "categoria" => w.categoria.trim().to_lowercase() == want,
        "cargo" => w.cargo.trim().to_lowercase() == want,
        "plaza" => w.plaza.trim().to_lowercase() == want,
        "es_cuadro" => {
            let want_bool = matches!(want.as_str(), "si" | "sí" | "true" | "1");
            w.es_cuadro == want_bool
        }
        "en_mision" => {
            let want_bool = matches!(want.as_str(), "si" | "sí" | "true" | "1");
            (w.en_mision || w.vinculo == "Misión") == want_bool
        }
        "plaza_ocupada" | "plazaOcupada" => {
            let want_bool = matches!(want.as_str(), "si" | "sí" | "true" | "1");
            w.plaza_ocupada == want_bool
        }
        other => match w.fields.get(other) {
            Some(serde_json::Value::String(s)) => s.trim().to_lowercase() == want,
            Some(serde_json::Value::Bool(b)) => {
                let want_bool = matches!(want.as_str(), "si" | "sí" | "true" | "1");
                *b == want_bool
            }
            Some(v) => v.to_string().trim().to_lowercase() == want,
            None => false,
        },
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
        include_vacantes: true,
        solo_cuadros: false,
    };

    let workers: Vec<WorkerRecord> = all_workers
        .into_iter()
        .filter(|w| worker_matches_filters(w, &active_filters))
        .collect();
    let refs: Vec<&WorkerRecord> = workers.iter().collect();

    let mut kpis = Vec::new();
    let mut charts = Vec::new();

    for w in &widgets {
        let filtered_refs: Vec<&WorkerRecord> = match (
            w.filter_key.as_deref().filter(|s| !s.trim().is_empty()),
            w.filter_value.as_deref().filter(|s| !s.trim().is_empty()),
        ) {
            (Some(fk), Some(fv)) => refs
                .iter()
                .copied()
                .filter(|row| worker_matches_widget_filter(row, fk, fv))
                .collect(),
            _ => refs.clone(),
        };

        if w.kind == "kpi" {
            kpis.push(DashboardKpiValue {
                widget_id: w.id.clone(),
                value: eval_metric_for_slice(w, &filtered_refs),
            });
        } else if w.kind == "chart" {
            let group_key = w.group_by.as_deref().unwrap_or("estamento");
            let mut buckets: BTreeMap<String, Vec<&WorkerRecord>> = BTreeMap::new();
            for row in &filtered_refs {
                let key = match group_key {
                    "categoria" => row.categoria.as_str(),
                    "grupo" => row.grupo.as_str(),
                    "vinculo" => row.vinculo.as_str(),
                    "cargo" => row.cargo.as_str(),
                    "plaza" => row.plaza.as_str(),
                    "estamento_con_cuadros" => {
                        if row.es_cuadro {
                            "Cuadros"
                        } else {
                            row.estamento.as_str()
                        }
                    }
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
/// Excluye filas vacantes del conteo de plazas cubiertas para reflejar altas/bajas reales.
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
    let mut base_occupied_count = 0_i64;
    let mut target_occupied_count = 0_i64;

    for w in base_workers {
        base_total = base_total + w.calculated_total_cents;
        if w.plaza_ocupada {
            base_occupied_count += 1;
            if !w.ci.trim().is_empty() {
                base_by_slot.insert((w.ci.as_str(), w.plaza.as_str()), w);
            }
        }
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
        if w.plaza_ocupada {
            entry.base_count += 1;
        }
        entry.base_total_cents = entry.base_total_cents + w.calculated_total_cents;
    }

    for w in target_workers {
        target_total = target_total + w.calculated_total_cents;
        if w.plaza_ocupada {
            target_occupied_count += 1;
            if !w.ci.trim().is_empty() {
                target_by_slot.insert((w.ci.as_str(), w.plaza.as_str()), w);
            }
        }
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
        if w.plaza_ocupada {
            entry.target_count += 1;
        }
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
        base_count: base_occupied_count,
        target_count: target_occupied_count,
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
    require_admin(actor)?;
    if typed_phrase.trim() != expected_phrase {
        let msg = format!("Confirmación inválida. Debe escribir exactamente: {expected_phrase}");
        return Err(RhError::Validation(msg));
    }
    Ok(())
}

pub fn list_approved_positions(conn: &Connection, year: i32) -> RhResult<Vec<ApprovedPosition>> {
    let mut stmt = conn.prepare(
        "SELECT id, year, area_label, cargo_label, approved_count, note, updated_at
         FROM approved_positions
         WHERE year = ?1
         ORDER BY area_label ASC, cargo_label ASC",
    )?;
    let rows = stmt
        .query_map(params![year], |r| {
            Ok(ApprovedPosition {
                id: r.get(0)?,
                year: r.get(1)?,
                area_label: r.get(2)?,
                cargo_label: r.get(3)?,
                approved_count: r.get(4)?,
                note: r.get(5)?,
                updated_at: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn save_approved_position(
    conn: &Connection,
    actor: &UserAccount,
    item: ApprovedPosition,
) -> RhResult<Vec<ApprovedPosition>> {
    require_admin(actor)?;
    if !(2000..=2100).contains(&item.year) {
        let msg = "El año de vigencia debe estar entre 2000 y 2100.";
        return Err(RhError::Validation(msg.into()));
    }
    let area = item.area_label.trim();
    if area.is_empty() {
        let msg = "El Área es obligatoria para la plaza aprobada.";
        return Err(RhError::Validation(msg.into()));
    }
    if item.approved_count < 0 {
        let msg = "La cantidad de plazas aprobadas no puede ser negativa.";
        return Err(RhError::Validation(msg.into()));
    }

    let id = if item.id.trim().is_empty() {
        format!("apr-{}", Uuid::new_v4())
    } else {
        item.id.trim().to_string()
    };
    let cargo = item.cargo_label.trim();
    let note = item.note.trim();
    let now = Utc::now().to_rfc3339();

    conn.execute(
        "INSERT INTO approved_positions (
            id, year, area_label, cargo_label, approved_count, note, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(year, area_label, cargo_label) DO UPDATE SET
            approved_count = excluded.approved_count,
            note = excluded.note,
            updated_at = excluded.updated_at",
        params![id, item.year, area, cargo, item.approved_count, note, now],
    )
    .map_err(|e| RhError::Conflict(format!("No se pudo guardar plaza aprobada: {e}")))?;

    list_approved_positions(conn, item.year)
}

pub fn delete_approved_position(
    conn: &Connection,
    actor: &UserAccount,
    id: &str,
    year: i32,
) -> RhResult<Vec<ApprovedPosition>> {
    require_admin(actor)?;
    conn.execute("DELETE FROM approved_positions WHERE id = ?1", params![id])?;
    list_approved_positions(conn, year)
}

pub fn get_approved_positions_overview(
    conn: &Connection,
    year: i32,
    month_id: Option<&str>,
) -> RhResult<ApprovedPositionsOverview> {
    let resolved_month_id = match month_id.filter(|s| !s.trim().is_empty()) {
        Some(mid) => Some(mid.to_string()),
        None => {
            let prefix = format!("{year}-%");
            conn.query_row(
                "SELECT month_id FROM months WHERE period LIKE ?1 ORDER BY period DESC LIMIT 1",
                params![prefix],
                |r| r.get(0),
            )
            .ok()
        }
    };

    let approved = list_approved_positions(conn, year)?;
    let workers = match &resolved_month_id {
        Some(mid) => load_month_workers(conn, mid)?,
        None => Vec::new(),
    };

    let mut counts: BTreeMap<(String, String), (String, String, i64, i64)> = BTreeMap::new();
    for w in &workers {
        let area_raw = w.estamento.trim().to_string();
        let cargo_raw = w.cargo.trim().to_string();
        let norm_key = (area_raw.to_lowercase(), cargo_raw.to_lowercase());
        let entry = counts
            .entry(norm_key)
            .or_insert((area_raw, cargo_raw, 0, 0));
        if w.plaza_ocupada {
            entry.2 += 1;
        } else {
            entry.3 += 1;
        }
    }

    let (specific_aps, area_aps): (Vec<ApprovedPosition>, Vec<ApprovedPosition>) = approved
        .into_iter()
        .partition(|ap| !ap.cargo_label.trim().is_empty());

    let mut rows = Vec::new();
    let mut consumed: HashSet<(String, String)> = HashSet::new();

    for ap in specific_aps {
        let norm_key = (
            ap.area_label.trim().to_lowercase(),
            ap.cargo_label.trim().to_lowercase(),
        );
        consumed.insert(norm_key.clone());
        let (occ, vac) = counts
            .get(&norm_key)
            .map(|(_, _, o, v)| (*o, *v))
            .unwrap_or((0, 0));
        rows.push(ApprovedPositionSummaryRow {
            id: Some(ap.id),
            year,
            area_label: ap.area_label,
            cargo_label: ap.cargo_label,
            approved_count: ap.approved_count,
            occupied_count: occ,
            vacant_count: vac,
            missing_count: ap.approved_count - occ,
            registered_gap: ap.approved_count - (occ + vac),
            note: ap.note,
        });
    }

    for ap in area_aps {
        let ap_area_lc = ap.area_label.trim().to_lowercase();
        let mut o_sum = 0_i64;
        let mut v_sum = 0_i64;
        for (norm_key, (_, _, o, v)) in &counts {
            if norm_key.0 == ap_area_lc && !consumed.contains(norm_key) {
                o_sum += *o;
                v_sum += *v;
                consumed.insert(norm_key.clone());
            }
        }
        rows.push(ApprovedPositionSummaryRow {
            id: Some(ap.id),
            year,
            area_label: ap.area_label,
            cargo_label: ap.cargo_label,
            approved_count: ap.approved_count,
            occupied_count: o_sum,
            vacant_count: v_sum,
            missing_count: ap.approved_count - o_sum,
            registered_gap: ap.approved_count - (o_sum + v_sum),
            note: ap.note,
        });
    }

    for (norm_key, (area, cargo, occ, vac)) in counts {
        if consumed.contains(&norm_key) {
            continue;
        }
        rows.push(ApprovedPositionSummaryRow {
            id: None,
            year,
            area_label: area,
            cargo_label: cargo,
            approved_count: 0,
            occupied_count: occ,
            vacant_count: vac,
            missing_count: -occ,
            registered_gap: -(occ + vac),
            note: "Sin cuota aprobada definida".to_string(),
        });
    }

    rows.sort_by(|a, b| {
        a.area_label
            .cmp(&b.area_label)
            .then_with(|| a.cargo_label.cmp(&b.cargo_label))
    });

    let total_approved = rows.iter().map(|r| r.approved_count).sum();
    let total_occupied = rows.iter().map(|r| r.occupied_count).sum();
    let total_vacant_registered = rows.iter().map(|r| r.vacant_count).sum();
    let total_missing = total_approved - total_occupied;

    Ok(ApprovedPositionsOverview {
        year,
        month_id: resolved_month_id,
        total_approved,
        total_occupied,
        total_vacant_registered,
        total_missing,
        rows,
    })
}

pub fn get_window_state(conn: &Connection) -> RhResult<Option<WindowStateConfig>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_state WHERE key = 'window_state'",
            [],
            |r| r.get(0),
        )
        .ok();
    match raw {
        Some(json) => Ok(serde_json::from_str(&json).ok()),
        None => Ok(None),
    }
}

pub fn save_window_state(conn: &Connection, state: &WindowStateConfig) -> RhResult<()> {
    let json = serde_json::to_string(state)?;
    conn.execute(
        "INSERT INTO app_state (key, value) VALUES ('window_state', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![json],
    )?;
    Ok(())
}
