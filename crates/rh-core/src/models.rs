use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::money::MoneyCents;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Estamentos oficiales en orden de plantilla hospitalaria.
pub const ESTAMENTOS: &[&str] = &[
    "Cuadros",
    "Médicos",
    "Estomatólogos",
    "Enfermería Superior",
    "Enfermeras Técnicas",
    "Tecnólogos",
    "Técnicos",
    "Operarios",
    "Servicios",
    "Administrativos",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Admin,
    Reader,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserAccount {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub can_export: bool,
    pub must_change_password: bool,
    pub active: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionInfo {
    pub user: UserAccount,
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonthRecord {
    pub month_id: String,
    pub period: String, // YYYY-MM
    pub label: String,
    pub closed: bool,
    pub source_note: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerRecord {
    pub id: String,
    pub month_id: String,
    pub row_order: i64,
    pub estamento: String,
    pub nombre: String,
    pub categoria: String,
    pub grupo: String,
    pub ci: String,
    pub cargo: String,
    pub vinculo: String, // Plantilla | Pluriempleo | Contrato Determinado | Misión
    pub plaza_ocupada: bool,
    pub en_mision: bool,
    pub excel_total_cents: Option<MoneyCents>,
    /// Valores de columnas dinámicas/base indexados por `key` de esquema.
    /// Las columnas de tipo Dinero se serializan como `i64` en centavos.
    pub fields: BTreeMap<String, serde_json::Value>,
    pub calculated_total_cents: MoneyCents,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    Money,
    Text,
    Integer,
    Ci11,
    Catalog,
    Boolean,
    Date,
    DecimalPercent,
    LongText,
    Calculated,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaColumn {
    pub key: String,
    pub label: String,
    pub field_type: FieldType,
    pub note: String,
    pub sort_order: i64,
    pub visible: bool,
    pub sums_to_total: bool,
    pub excel_col: Option<String>,
    pub required: bool,
    pub unique_in_month: bool,
    pub default_value: Option<String>,
    pub catalog_key: Option<String>,
    pub formula: Option<String>,
    pub format: Option<String>,
    pub width: i64,
    pub editable_by_role: String, // "admin" | "none"
    pub exportable: bool,
    pub locked_base: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogItem {
    pub id: String,
    pub catalog_key: String, // estamentos | categorias | vinculos | cargos
    pub code: String,
    pub label: String,
    pub sort_order: i64,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SalaryScale {
    pub grupo: String,
    pub salario_escala_cents: MoneyCents,
    pub description: String,
    pub sort_order: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditSeverity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditStatus {
    Open,
    Applied,
    Ignored,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditItem {
    pub id: String,
    pub month_id: String,
    pub worker_id: Option<String>,
    pub worker_name: String,
    pub ci: String,
    pub kind: String, // total_mismatch | invalid_ci | group_normalized | invalid_money | duplicate_ci
    pub severity: AuditSeverity,
    pub message: String,
    pub field_key: Option<String>,
    pub current_value: String,
    pub suggested_value: Option<String>,
    pub status: AuditStatus,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardWidget {
    pub id: String,
    pub kind: String, // "kpi" | "chart"
    pub title: String,
    pub subtitle: String,
    pub metric: String, // "count" | "sum" | "avg" | "vacantes" | "pluriempleo" | "mision"
    pub column_key: String,
    pub group_by: Option<String>,
    pub chart_type: Option<String>, // "bar" | "line" | "pie" | "stacked_bar"
    pub sort_order: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComparisonEstamentoRow {
    pub estamento: String,
    pub base_count: i64,
    pub target_count: i64,
    pub delta_count: i64,
    pub base_total_cents: MoneyCents,
    pub target_total_cents: MoneyCents,
    pub delta_total_cents: MoneyCents,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComparisonMovement {
    pub ci: String,
    pub nombre: String,
    pub estamento: String,
    pub kind: String, // "alta" | "baja" | "cambio"
    pub detail: String,
    pub base_total_cents: MoneyCents,
    pub target_total_cents: MoneyCents,
    pub delta_cents: MoneyCents,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComparisonReport {
    pub base_month_id: String,
    pub target_month_id: String,
    pub base_count: i64,
    pub target_count: i64,
    pub base_total_cents: MoneyCents,
    pub target_total_cents: MoneyCents,
    pub estamentos: Vec<ComparisonEstamentoRow>,
    pub movements: Vec<ComparisonMovement>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SheetPreview {
    pub sheet_name: String,
    pub detected_period: Option<String>,
    pub estimated_workers: usize,
    pub detected_separators: Vec<String>,
    pub total_calculated_cents: MoneyCents,
    pub total_excel_cents: MoneyCents,
    pub audit_warnings: usize,
    pub sample_rows: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportSheetMapping {
    pub sheet_name: String,
    pub target_period: String, // YYYY-MM
    pub selected: bool,
    pub replace_existing: bool,
    pub column_overrides: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportSummary {
    pub month_id: String,
    pub period: String,
    pub imported_workers: usize,
    pub separators_skipped: usize,
    pub audit_items_created: usize,
    pub backup_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportScope {
    SingleMonth {
        month_id: String,
    },
    Range {
        from_period: String,
        to_period: String,
    },
    FullYear {
        year: i32,
    },
    CleanTemplate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupInfo {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
    pub integrity_ok: bool,
    pub created_at: String,
}
