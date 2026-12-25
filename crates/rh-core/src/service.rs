use chrono::Utc;
use rusqlite::{params, Connection};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

use crate::ci::validate_period;
use crate::error::{RhError, RhResult};
use crate::models::{
    ComparisonEstamentoRow, ComparisonMovement, ComparisonReport, MonthRecord, Role, UserAccount,
    WorkerRecord,
};
use crate::money::MoneyCents;

pub fn create_empty_month(
    conn: &Connection,
    actor: &UserAccount,
    period: &str,
    label: &str,
) -> RhResult<MonthRecord> {
    crate::auth::require_admin(actor)?;
    validate_period(period)?;

    let month_id = format!("m-{}", Uuid::new_v4());
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO months (month_id, period, label, closed, source_note, created_at, updated_at)
         VALUES (?1, ?2, ?3, 0, 'Creado manualmente', ?4, ?4)",
        params![month_id, period, label.trim(), now],
    )
    .map_err(|e| RhError::Conflict(format!("No se pudo crear el mes {period}: {e}")))?;

    Ok(MonthRecord {
        month_id,
        period: period.to_string(),
        label: label.trim().to_string(),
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
    crate::auth::require_admin(actor)?;
    validate_period(target_period)?;

    let new_month_id = format!("m-{}", Uuid::new_v4());
    let now = Utc::now().to_rfc3339();
    let tx = conn.transaction()?;

    tx.execute(
        "INSERT INTO months (month_id, period, label, closed, source_note, created_at, updated_at)
         VALUES (?1, ?2, ?3, 0, ?4, ?5, ?5)",
        params![
            new_month_id,
            target_period,
            target_label.trim(),
            format!("Copiado desde {source_month_id}"),
            now
        ],
    )?;

    let mut stmt = tx.prepare(
        "SELECT row_order, estamento, nombre, categoria, grupo, ci, cargo, vinculo,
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
                r.get::<_, i64>(8)?,
                r.get::<_, i64>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, i64>(11)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);

    for (ord, est, nom, cat, grp, ci, crg, vin, occ, mis, fjson, calc) in rows {
        tx.execute(
            "INSERT INTO workers (
                id, month_id, row_order, estamento, nombre, categoria, grupo, ci, cargo,
                vinculo, plaza_ocupada, en_mision, excel_total_cents, fields_json,
                calculated_total_cents, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, NULL, ?13, ?14, ?15)",
            params![
                Uuid::new_v4().to_string(),
                new_month_id,
                ord,
                est,
                nom,
                cat,
                grp,
                ci,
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
        label: target_label.trim().to_string(),
        closed: false,
        source_note: format!("Copiado desde {source_month_id}"),
        created_at: now.clone(),
        updated_at: now,
    })
}

/// Recalcula salario escala SOLO en meses abiertos; nunca reescribe meses cerrados.
pub fn apply_salary_scales_to_open_months(
    conn: &mut Connection,
    actor: &UserAccount,
) -> RhResult<usize> {
    crate::auth::require_admin(actor)?;
    let tx = conn.transaction()?;

    let mut scales = HashMap::new();
    let mut s_stmt = tx.prepare("SELECT grupo, salario_escala_cents FROM salary_scales")?;
    for row in s_stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (g, c) = row?;
        scales.insert(g, c);
    }
    drop(s_stmt);

    let mut w_stmt = tx.prepare(
        "SELECT w.id, w.grupo, w.fields_json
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
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    drop(w_stmt);

    let mut sum_keys = Vec::new();
    let mut k_stmt = tx.prepare("SELECT key FROM schema_columns WHERE sums_to_total = 1")?;
    for row in k_stmt.query_map([], |r| r.get::<_, String>(0))? {
        sum_keys.push(row?);
    }
    drop(k_stmt);

    let mut updated = 0_usize;
    let now = Utc::now().to_rfc3339();
    for (id, grupo, fjson) in targets {
        if let Some(&new_scale) = scales.get(&grupo) {
            let mut fields: BTreeMap<String, serde_json::Value> =
                serde_json::from_str(&fjson).unwrap_or_default();
            fields.insert("sal_escala".to_string(), serde_json::json!(new_scale));
            let total_cents: i64 = sum_keys
                .iter()
                .filter_map(|k| fields.get(k).and_then(|v| v.as_i64()))
                .sum();
            tx.execute(
                "UPDATE workers SET fields_json = ?1, calculated_total_cents = ?2, updated_at = ?3 WHERE id = ?4",
                params![serde_json::to_string(&fields)?, total_cents, now, id],
            )?;
            updated += 1;
        }
    }

    tx.commit()?;
    Ok(updated)
}

/// Genera informe comparativo entre dos meses reales: KPI, estamentos y movimientos persona por persona.
pub fn compare_months(
    base_month_id: &str,
    target_month_id: &str,
    base_workers: &[WorkerRecord],
    target_workers: &[WorkerRecord],
) -> ComparisonReport {
    let mut est_map: BTreeMap<String, ComparisonEstamentoRow> = BTreeMap::new();
    let mut base_by_ci: HashMap<&str, &WorkerRecord> = HashMap::new();
    let mut target_by_ci: HashMap<&str, &WorkerRecord> = HashMap::new();

    let mut base_total = MoneyCents::ZERO;
    let mut target_total = MoneyCents::ZERO;

    for w in base_workers {
        base_total = base_total + w.calculated_total_cents;
        base_by_ci.insert(&w.ci, w);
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
        target_by_ci.insert(&w.ci, w);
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
    for (ci, tw) in &target_by_ci {
        match base_by_ci.get(ci) {
            None => movements.push(ComparisonMovement {
                ci: (*ci).to_string(),
                nombre: tw.nombre.clone(),
                estamento: tw.estamento.clone(),
                kind: "alta".to_string(),
                detail: format!("Ingreso en {}", tw.cargo),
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
                        ci: (*ci).to_string(),
                        nombre: tw.nombre.clone(),
                        estamento: tw.estamento.clone(),
                        kind: "cambio".to_string(),
                        detail: format!(
                            "Cargo: {} → {} · Grupo: {} → {}",
                            bw.cargo, tw.cargo, bw.grupo, tw.grupo
                        ),
                        base_total_cents: bw.calculated_total_cents,
                        target_total_cents: tw.calculated_total_cents,
                        delta_cents: delta,
                    });
                }
            }
        }
    }

    for (ci, bw) in &base_by_ci {
        if !target_by_ci.contains_key(ci) {
            movements.push(ComparisonMovement {
                ci: (*ci).to_string(),
                nombre: bw.nombre.clone(),
                estamento: bw.estamento.clone(),
                kind: "baja".to_string(),
                detail: format!("Baja desde {}", bw.cargo),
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
        return Err(RhError::PermissionDenied(
            "Solo el Administrador puede ejecutar operaciones de Zona Peligrosa.".into(),
        ));
    }
    if typed_phrase.trim() != expected_phrase {
        return Err(RhError::Validation(format!(
            "Confirmación inválida. Debe escribir exactamente: {expected_phrase}"
        )));
    }
    Ok(())
}
