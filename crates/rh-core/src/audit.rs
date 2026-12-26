use chrono::Utc;
use rusqlite::{params, Connection};
use std::collections::HashMap;
use uuid::Uuid;

use crate::auth::require_admin;
use crate::ci::{normalize_grupo, Ci11};
use crate::error::RhResult;
use crate::models::{
    AuditBatchOutcome, AuditBatchResult, AuditItem, AuditSeverity, AuditStatus, UserAccount,
    WorkerRecord,
};
use crate::money::MoneyCents;

/// Ejecuta reglas reales de auditoría sobre un mes:
/// - Total calculado no cuadra contra columna Z de Excel
/// - Plaza ocupada sin CI (`missing_ci`) o CI inválido (`invalid_ci`); las vacantes con CI vacío son válidas
/// - Grupo escala normalizado (`X1` / `x`)
/// - Duplicado exacto de `(CI, plaza)` en el mismo mes (con CI no vacío)
/// - Duplicado de `id_tarjeta` en el mismo mes
pub fn audit_month_workers(month_id: &str, workers: &[WorkerRecord]) -> Vec<AuditItem> {
    let mut items = Vec::new();
    let mut slot_counts: HashMap<(String, String), usize> = HashMap::new();
    let mut card_counts: HashMap<i64, usize> = HashMap::new();
    let now = Utc::now().to_rfc3339();

    for w in workers {
        let trimmed_ci = w.ci.trim();
        if !trimmed_ci.is_empty() {
            let key = (trimmed_ci.to_string(), w.plaza.trim().to_string());
            *slot_counts.entry(key).or_insert(0) += 1;
        }
        if let Some(cid) = w.id_tarjeta {
            *card_counts.entry(cid).or_insert(0) += 1;
        }

        if trimmed_ci.is_empty() {
            if w.plaza_ocupada {
                items.push(AuditItem {
                    id: Uuid::new_v4().to_string(),
                    month_id: month_id.to_string(),
                    worker_id: Some(w.id.clone()),
                    worker_name: w.nombre.clone(),
                    ci: String::new(),
                    kind: "missing_ci".to_string(),
                    severity: AuditSeverity::Error,
                    message: "Plaza cubierta sin Carnet de Identidad (Sin CI).".to_string(),
                    field_key: Some("ci".to_string()),
                    current_value: String::new(),
                    suggested_value: None,
                    status: AuditStatus::Open,
                    created_at: now.clone(),
                });
            }
        } else if Ci11::parse(trimmed_ci).is_err() {
            items.push(AuditItem {
                id: Uuid::new_v4().to_string(),
                month_id: month_id.to_string(),
                worker_id: Some(w.id.clone()),
                worker_name: w.nombre.clone(),
                ci: w.ci.clone(),
                kind: "invalid_ci".to_string(),
                severity: AuditSeverity::Error,
                message: format!("CI '{}' no cumple formato estricto de 11 dígitos.", w.ci),
                field_key: Some("ci".to_string()),
                current_value: w.ci.clone(),
                suggested_value: None,
                status: AuditStatus::Open,
                created_at: now.clone(),
            });
        }

        let (normalized, note) = normalize_grupo(&w.grupo);
        if let Some(msg) = note {
            items.push(AuditItem {
                id: Uuid::new_v4().to_string(),
                month_id: month_id.to_string(),
                worker_id: Some(w.id.clone()),
                worker_name: w.nombre.clone(),
                ci: w.ci.clone(),
                kind: "group_normalized".to_string(),
                severity: AuditSeverity::Warning,
                message: msg,
                field_key: Some("grupo".to_string()),
                current_value: w.grupo.clone(),
                suggested_value: Some(normalized),
                status: AuditStatus::Open,
                created_at: now.clone(),
            });
        }

        if let Some(excel_total) = w.excel_total_cents {
            if excel_total != w.calculated_total_cents {
                let diff = w.calculated_total_cents - excel_total;
                items.push(AuditItem {
                    id: Uuid::new_v4().to_string(),
                    month_id: month_id.to_string(),
                    worker_id: Some(w.id.clone()),
                    worker_name: w.nombre.clone(),
                    ci: w.ci.clone(),
                    kind: "total_mismatch".to_string(),
                    severity: AuditSeverity::Error,
                    message: format!(
                        "Total calculado ({}) difiere de columna Z ({}). Diferencia: {}.",
                        w.calculated_total_cents.format_cuban(),
                        excel_total.format_cuban(),
                        MoneyCents(diff.0).format_cuban()
                    ),
                    field_key: Some("total_calculado".to_string()),
                    current_value: excel_total.format_cuban(),
                    suggested_value: Some(w.calculated_total_cents.format_cuban()),
                    status: AuditStatus::Open,
                    created_at: now.clone(),
                });
            }
        }
    }

    for ((ci, plaza), count) in slot_counts {
        if count > 1 && !ci.is_empty() {
            items.push(AuditItem {
                id: Uuid::new_v4().to_string(),
                month_id: month_id.to_string(),
                worker_id: None,
                worker_name: format!("{count} registros comparten CI y plaza ({plaza})"),
                ci: ci.clone(),
                kind: "duplicate_ci".to_string(),
                severity: AuditSeverity::Error,
                message: format!(
                    "El CI '{ci}' aparece duplicado {count} veces en la misma plaza '{plaza}'."
                ),
                field_key: Some("ci".to_string()),
                current_value: ci,
                suggested_value: None,
                status: AuditStatus::Open,
                created_at: now.clone(),
            });
        }
    }

    for (card_id, count) in card_counts {
        if count > 1 {
            items.push(AuditItem {
                id: Uuid::new_v4().to_string(),
                month_id: month_id.to_string(),
                worker_id: None,
                worker_name: format!("{count} registros comparten ID Tarjeta #{card_id}"),
                ci: String::new(),
                kind: "duplicate_card_id".to_string(),
                severity: AuditSeverity::Error,
                message: format!(
                    "El ID de tarjeta #{card_id} aparece {count} veces en el mismo mes."
                ),
                field_key: Some("id_tarjeta".to_string()),
                current_value: card_id.to_string(),
                suggested_value: None,
                status: AuditStatus::Open,
                created_at: now.clone(),
            });
        }
    }

    items
}

pub fn save_audit_items(conn: &Connection, items: &[AuditItem]) -> RhResult<()> {
    for item in items {
        let sev = match item.severity {
            AuditSeverity::Error => "error",
            AuditSeverity::Warning => "warning",
            AuditSeverity::Info => "info",
        };
        let status = match item.status {
            AuditStatus::Open => "open",
            AuditStatus::Applied => "applied",
            AuditStatus::Ignored => "ignored",
        };
        conn.execute(
            "INSERT INTO audit_items (
                id, month_id, worker_id, worker_name, ci, kind, severity, message,
                field_key, current_value, suggested_value, status, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                item.id,
                item.month_id,
                item.worker_id,
                item.worker_name,
                item.ci,
                item.kind,
                sev,
                item.message,
                item.field_key,
                item.current_value,
                item.suggested_value,
                status,
                item.created_at
            ],
        )?;
    }
    Ok(())
}

fn parse_severity(s: &str) -> AuditSeverity {
    match s {
        "error" => AuditSeverity::Error,
        "info" => AuditSeverity::Info,
        _ => AuditSeverity::Warning,
    }
}

fn parse_status(s: &str) -> AuditStatus {
    match s {
        "applied" => AuditStatus::Applied,
        "ignored" => AuditStatus::Ignored,
        _ => AuditStatus::Open,
    }
}

pub fn list_audit_items(conn: &Connection, month_id: Option<&str>) -> RhResult<Vec<AuditItem>> {
    let mapper = |r: &rusqlite::Row<'_>| {
        let sev_s: String = r.get(6)?;
        let st_s: String = r.get(11)?;
        Ok(AuditItem {
            id: r.get(0)?,
            month_id: r.get(1)?,
            worker_id: r.get(2)?,
            worker_name: r.get(3)?,
            ci: r.get(4)?,
            kind: r.get(5)?,
            severity: parse_severity(&sev_s),
            message: r.get(7)?,
            field_key: r.get(8)?,
            current_value: r.get(9)?,
            suggested_value: r.get(10)?,
            status: parse_status(&st_s),
            created_at: r.get(12)?,
        })
    };

    let items = if let Some(mid) = month_id.filter(|m| !m.trim().is_empty()) {
        let mut stmt = conn.prepare(
            "SELECT id, month_id, worker_id, worker_name, ci, kind, severity, message,
                    field_key, current_value, suggested_value, status, created_at
             FROM audit_items WHERE month_id = ?1 ORDER BY created_at DESC",
        )?;
        let iter = stmt.query_map(params![mid], mapper)?;
        iter.collect::<Result<Vec<_>, _>>()?
    } else {
        let mut stmt = conn.prepare(
            "SELECT id, month_id, worker_id, worker_name, ci, kind, severity, message,
                    field_key, current_value, suggested_value, status, created_at
             FROM audit_items ORDER BY created_at DESC",
        )?;
        let iter = stmt.query_map([], mapper)?;
        iter.collect::<Result<Vec<_>, _>>()?
    };
    Ok(items)
}

type AuditMetaRow = Option<(
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
)>;

pub fn update_audit_status(
    conn: &mut Connection,
    actor: &UserAccount,
    ids: &[String],
    status: AuditStatus,
) -> RhResult<AuditBatchResult> {
    require_admin(actor)?;
    if ids.is_empty() {
        return Ok(AuditBatchResult {
            items: list_audit_items(conn, None)?,
            applied_count: 0,
            ignored_count: 0,
            reopened_count: 0,
            not_applied_count: 0,
            error_count: 0,
            outcomes: Vec::new(),
        });
    }

    let tx = conn.transaction()?;
    let now = Utc::now().to_rfc3339();
    let mut applied_count = 0_usize;
    let mut ignored_count = 0_usize;
    let mut reopened_count = 0_usize;
    let mut not_applied_count = 0_usize;
    let mut error_count = 0_usize;
    let mut outcomes = Vec::new();

    for id in ids {
        let row: AuditMetaRow = tx
            .query_row(
                "SELECT month_id, worker_id, field_key, suggested_value, status
                 FROM audit_items WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .ok();

        let Some((month_id, worker_id, field_key, suggested_value, current_status)) = row else {
            error_count += 1;
            outcomes.push(AuditBatchOutcome {
                id: id.clone(),
                outcome: "error".to_string(),
                reason: format!("Hallazgo '{id}' no encontrado."),
            });
            continue;
        };

        match status {
            AuditStatus::Ignored => {
                tx.execute(
                    "UPDATE audit_items SET status = 'ignored' WHERE id = ?1",
                    params![id],
                )?;
                ignored_count += 1;
                outcomes.push(AuditBatchOutcome {
                    id: id.clone(),
                    outcome: "ignored".to_string(),
                    reason: "Marcado como ignorado.".to_string(),
                });
            }
            AuditStatus::Open => {
                tx.execute(
                    "UPDATE audit_items SET status = 'open' WHERE id = ?1",
                    params![id],
                )?;
                reopened_count += 1;
                outcomes.push(AuditBatchOutcome {
                    id: id.clone(),
                    outcome: "reopened".to_string(),
                    reason: "Reabierto como pendiente.".to_string(),
                });
            }
            AuditStatus::Applied => {
                if current_status == "applied" {
                    not_applied_count += 1;
                    outcomes.push(AuditBatchOutcome {
                        id: id.clone(),
                        outcome: "not_applied".to_string(),
                        reason: "El hallazgo ya estaba marcado como aplicado.".to_string(),
                    });
                    continue;
                }
                if current_status == "ignored" {
                    not_applied_count += 1;
                    outcomes.push(AuditBatchOutcome {
                        id: id.clone(),
                        outcome: "not_applied".to_string(),
                        reason: "El hallazgo está ignorado; reábralo antes de intentar aplicarlo."
                            .to_string(),
                    });
                    continue;
                }

                let (Some(wid), Some(fkey)) = (worker_id.as_deref(), field_key.as_deref()) else {
                    not_applied_count += 1;
                    outcomes.push(AuditBatchOutcome {
                        id: id.clone(),
                        outcome: "not_applied".to_string(),
                        reason: "Sin corrección automática aplicable; corrija manualmente."
                            .to_string(),
                    });
                    continue;
                };

                let closed: Option<i64> = tx
                    .query_row(
                        "SELECT closed FROM months WHERE month_id = ?1",
                        params![month_id],
                        |r| r.get(0),
                    )
                    .ok();
                match closed {
                    None => {
                        error_count += 1;
                        outcomes.push(AuditBatchOutcome {
                            id: id.clone(),
                            outcome: "error".to_string(),
                            reason: "El mes asociado al hallazgo ya no existe.".to_string(),
                        });
                        continue;
                    }
                    Some(c) if c != 0 => {
                        error_count += 1;
                        outcomes.push(AuditBatchOutcome {
                            id: id.clone(),
                            outcome: "error".to_string(),
                            reason: "El mes está cerrado y no permite correcciones.".to_string(),
                        });
                        continue;
                    }
                    Some(_) => {}
                }

                let affected_res = if fkey == "grupo" {
                    if let Some(sugg) = suggested_value.as_deref().filter(|s| !s.trim().is_empty())
                    {
                        Ok(tx.execute(
                            "UPDATE workers SET grupo = ?1, updated_at = ?2 WHERE id = ?3",
                            params![sugg, now, wid],
                        )?)
                    } else {
                        Err("No hay un valor sugerido para corregir el grupo.")
                    }
                } else if fkey == "total_calculado" {
                    Ok(tx.execute(
                        "UPDATE workers
                         SET excel_total_cents = calculated_total_cents, updated_at = ?1
                         WHERE id = ?2",
                        params![now, wid],
                    )?)
                } else {
                    Err("Este tipo de hallazgo requiere corrección manual en Plantilla.")
                };

                match affected_res {
                    Ok(affected) if affected > 0 => {
                        tx.execute(
                            "UPDATE audit_items SET status = 'applied' WHERE id = ?1",
                            params![id],
                        )?;
                        applied_count += 1;
                        outcomes.push(AuditBatchOutcome {
                            id: id.clone(),
                            outcome: "applied".to_string(),
                            reason: "Corrección aplicada en SQLite.".to_string(),
                        });
                    }
                    Ok(_) => {
                        not_applied_count += 1;
                        outcomes.push(AuditBatchOutcome {
                            id: id.clone(),
                            outcome: "not_applied".to_string(),
                            reason: "No se modificó ningún trabajador (registro inexistente)."
                                .to_string(),
                        });
                    }
                    Err(reason) => {
                        not_applied_count += 1;
                        outcomes.push(AuditBatchOutcome {
                            id: id.clone(),
                            outcome: "not_applied".to_string(),
                            reason: reason.to_string(),
                        });
                    }
                }
            }
        }
    }

    tx.commit()?;
    Ok(AuditBatchResult {
        items: list_audit_items(conn, None)?,
        applied_count,
        ignored_count,
        reopened_count,
        not_applied_count,
        error_count,
        outcomes,
    })
}
