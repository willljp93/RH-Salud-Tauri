use chrono::Utc;
use rusqlite::{params, Connection};
use std::collections::HashMap;
use uuid::Uuid;

use crate::ci::{normalize_grupo, Ci11};
use crate::error::RhResult;
use crate::models::{AuditItem, AuditSeverity, AuditStatus, WorkerRecord};
use crate::money::MoneyCents;

/// Ejecuta reglas reales de auditoría sobre un mes:
/// - Total calculado no cuadra contra columna Z de Excel
/// - CI inválido o que no tiene 11 dígitos
/// - Grupo escala normalizado (X1 / x)
/// - CI duplicados dentro del mismo mes
pub fn audit_month_workers(
    month_id: &str,
    workers: &[WorkerRecord],
) -> Vec<AuditItem> {
    let mut items = Vec::new();
    let mut ci_counts: HashMap<String, usize> = HashMap::new();
    let now = Utc::now().to_rfc3339();

    for w in workers {
        *ci_counts.entry(w.ci.clone()).or_insert(0) += 1;

        if Ci11::parse(&w.ci).is_err() {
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
                        "Total calculado ({}) no cuadra con columna Z de Excel ({}). Diferencia: {}.",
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

    for (ci, count) in ci_counts {
        if count > 1 && !ci.is_empty() {
            items.push(AuditItem {
                id: Uuid::new_v4().to_string(),
                month_id: month_id.to_string(),
                worker_id: None,
                worker_name: format!("{count} registros comparten CI"),
                ci: ci.clone(),
                kind: "duplicate_ci".to_string(),
                severity: AuditSeverity::Error,
                message: format!("El CI '{ci}' aparece duplicado {count} veces en el mes."),
                field_key: Some("ci".to_string()),
                current_value: ci,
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
