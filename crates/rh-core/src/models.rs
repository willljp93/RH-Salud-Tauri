use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::money::MoneyCents;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Áreas oficiales en orden de plantilla hospitalaria (Cuadro es un marcador aparte).
pub const ESTAMENTOS: &[&str] = &[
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
#[serde(rename_all = "camelCase")]
pub struct UserAccount {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub can_export: bool,
    pub must_change_password: bool,
    pub active: bool,
    pub created_at: String,
    #[serde(default)]
    pub avatar_data: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginUserProfile {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub avatar_data: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemUiSettings {
    pub login_picker_enabled: bool,
    pub show_avatars_in_login: bool,
    pub institution_name: String,
}

impl Default for SystemUiSettings {
    fn default() -> Self {
        Self {
            login_picker_enabled: true,
            show_avatars_in_login: true,
            institution_name: "Plantilla Hospitalaria".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub user: UserAccount,
    pub token: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapResult {
    pub session: SessionInfo,
    pub recovery_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasswordResetResult {
    pub new_recovery_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserSaveInput {
    pub id: Option<String>,
    pub username: String,
    pub display_name: String,
    pub role: Role,
    pub can_export: bool,
    pub active: bool,
    pub initial_password: Option<String>,
    #[serde(default)]
    pub avatar_data: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserSaveResult {
    pub users: Vec<UserAccount>,
    pub recovery_code: Option<String>,
    pub temporary_password: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthAuditEntry {
    pub id: String,
    pub event_type: String,
    pub username: String,
    pub user_id: Option<String>,
    pub success: bool,
    pub detail: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
pub struct WorkerRecord {
    pub id: String,
    pub month_id: String,
    pub row_order: i64,
    #[serde(default)]
    pub id_tarjeta: Option<i64>,
    pub estamento: String,
    pub nombre: String,
    pub categoria: String,
    pub grupo: String,
    pub ci: String,
    pub plaza: String,
    pub cargo: String,
    pub vinculo: String, // Plantilla | Pluriempleo | Contrato Determinado | Misión
    pub plaza_ocupada: bool,
    pub en_mision: bool,
    #[serde(default)]
    pub es_cuadro: bool,
    #[serde(default)]
    pub certificado_medico: bool,
    #[serde(default)]
    pub licencia_maternidad: bool,
    pub excel_total_cents: Option<MoneyCents>,
    /// Valores de columnas dinámicas/base indexados por `key` de esquema.
    /// Las columnas de tipo Dinero se serializan como `i64` en centavos.
    pub fields: BTreeMap<String, serde_json::Value>,
    pub calculated_total_cents: MoneyCents,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerQuery {
    pub month_id: String,
    pub search: Option<String>,
    pub estamentos: Option<Vec<String>>,
    pub vinculos: Option<Vec<String>>,
    pub grupos: Option<Vec<String>>,
    pub cargos: Option<Vec<String>>,
    pub plazas: Option<Vec<String>>,
    pub plaza_ocupada: Option<bool>,
    pub include_vacantes: Option<bool>,
    pub solo_cuadros: Option<bool>,
    pub group_by: Option<String>,
    pub sort_by: Option<String>,
    pub sort_dir: Option<String>,
    pub page: Option<usize>,
    pub page_size: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSummary {
    pub group_key: String,
    pub label: String,
    pub count: usize,
    pub occupied_count: usize,
    pub vacant_count: usize,
    pub mision_count: usize,
    pub pluriempleo_count: usize,
    pub cuadro_count: usize,
    pub total_cents: MoneyCents,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerPageResult {
    pub items: Vec<WorkerRecord>,
    pub total_count: usize,
    pub filtered_count: usize,
    pub grand_total_cents: MoneyCents,
    pub group_summaries: Vec<GroupSummary>,
    #[serde(default)]
    pub filtered_ids: Vec<String>,
    pub page: usize,
    pub page_size: usize,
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
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
pub struct CatalogItem {
    pub id: String,
    pub catalog_key: String, // estamentos | categorias | vinculos | cargos | grupos
    pub code: String,
    pub label: String,
    pub sort_order: i64,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedPosition {
    pub id: String,
    pub year: i32,
    pub area_label: String,
    pub cargo_label: String,
    pub approved_count: i64,
    pub note: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedPositionSummaryRow {
    pub id: Option<String>,
    pub year: i32,
    pub area_label: String,
    pub cargo_label: String,
    pub approved_count: i64,
    pub occupied_count: i64,
    pub vacant_count: i64,
    pub missing_count: i64,
    pub registered_gap: i64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovedPositionsOverview {
    pub year: i32,
    pub month_id: Option<String>,
    pub total_approved: i64,
    pub total_occupied: i64,
    pub total_vacant_registered: i64,
    pub total_missing: i64,
    pub rows: Vec<ApprovedPositionSummaryRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SalaryScale {
    pub grupo: String,
    pub salario_escala_cents: MoneyCents,
    pub description: String,
    pub sort_order: i64,
    pub effective_from: Option<String>,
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
#[serde(rename_all = "camelCase")]
pub struct AuditItem {
    pub id: String,
    pub month_id: String,
    pub worker_id: Option<String>,
    pub worker_name: String,
    pub ci: String,
    /// Tipo de hallazgo: total_mismatch | invalid_ci | missing_ci | group_normalized |
    /// invalid_money | duplicate_ci | duplicate_card_id | unknown_catalog
    pub kind: String,
    pub severity: AuditSeverity,
    pub message: String,
    pub field_key: Option<String>,
    pub current_value: String,
    pub suggested_value: Option<String>,
    pub status: AuditStatus,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditBatchOutcome {
    pub id: String,
    pub outcome: String, // "applied" | "ignored" | "reopened" | "not_applied" | "error"
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditBatchResult {
    pub items: Vec<AuditItem>,
    pub applied_count: usize,
    pub ignored_count: usize,
    pub reopened_count: usize,
    pub not_applied_count: usize,
    pub error_count: usize,
    pub outcomes: Vec<AuditBatchOutcome>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
    pub filter_key: Option<String>,
    pub filter_value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardKpiValue {
    pub widget_id: String,
    pub value: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardChartPoint {
    pub label: String,
    pub value: f64,
    pub raw_value: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardChartData {
    pub widget_id: String,
    pub points: Vec<DashboardChartPoint>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardFilter {
    pub search: Option<String>,
    pub estamentos: Option<Vec<String>>,
    pub vinculos: Option<Vec<String>>,
    pub grupos: Option<Vec<String>>,
    pub cargos: Option<Vec<String>>,
    pub plazas: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardSummaryResponse {
    pub month_id: String,
    pub total_worker_count: usize,
    pub worker_count: usize,
    pub kpis: Vec<DashboardKpiValue>,
    pub charts: Vec<DashboardChartData>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
pub struct ComparisonMovement {
    pub id: String,
    pub ci: String,
    pub plaza: String,
    pub nombre: String,
    pub estamento: String,
    pub kind: String, // "alta" | "baja" | "cambio"
    pub detail: String,
    pub base_total_cents: MoneyCents,
    pub target_total_cents: MoneyCents,
    pub delta_cents: MoneyCents,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
pub struct SheetPreview {
    pub sheet_name: String,
    pub detected_period: Option<String>,
    pub estimated_workers: usize,
    pub detected_separators: Vec<String>,
    pub total_calculated_cents: MoneyCents,
    pub total_excel_cents: MoneyCents,
    pub audit_warnings: usize,
    pub sample_rows: Vec<String>,
    pub row_errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelDetectedColumn {
    pub index: usize,
    pub letter: String,
    pub header_text: String,
    pub mapped_key: Option<String>,
    #[serde(default)]
    pub inferred_type: Option<FieldType>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelScaleDiff {
    pub grupo: String,
    pub current_cents: Option<MoneyCents>,
    pub detected_cents: MoneyCents,
    pub conflict_values_cents: Vec<MoneyCents>,
    pub worker_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelDiffSummary {
    pub period: String,
    pub existing_month_id: Option<String>,
    pub existing_month_label: Option<String>,
    pub existing_closed: bool,
    pub new_workers_count: usize,
    pub updated_workers_count: usize,
    pub unchanged_workers_count: usize,
    pub removed_workers_count: usize,
    pub vacant_count: usize,
    pub cuadros_count: usize,
    pub legacy_cuadro_rows: usize,
    pub new_areas: Vec<String>,
    pub new_cargos: Vec<String>,
    pub new_grupos: Vec<String>,
    pub new_categorias: Vec<String>,
    pub sample_diffs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelPreviewWorker {
    pub row_number: usize,
    pub id_tarjeta: Option<i64>,
    pub estamento: String,
    pub nombre: String,
    pub ci: String,
    pub plaza: String,
    pub cargo: String,
    pub vinculo: String,
    pub es_cuadro: bool,
    pub plaza_ocupada: bool,
    pub en_mision: bool,
    pub certificado_medico: bool,
    pub licencia_maternidad: bool,
    pub calculated_total_cents: MoneyCents,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcelSheetAnalysis {
    pub sheet_name: String,
    #[serde(default)]
    pub file_sha256: String,
    pub detected_period: Option<String>,
    pub estimated_workers: usize,
    pub vacant_count: usize,
    pub cuadros_count: usize,
    pub legacy_cuadro_rows: usize,
    pub separators_skipped: usize,
    pub detected_separators: Vec<String>,
    pub detected_columns: Vec<ExcelDetectedColumn>,
    pub total_calculated_cents: MoneyCents,
    pub total_excel_cents: MoneyCents,
    pub reconciliation_diff_cents: MoneyCents,
    pub audit_warnings: usize,
    pub row_errors: Vec<String>,
    pub diff_vs_db: Option<ExcelDiffSummary>,
    #[serde(default)]
    pub scale_diffs: Vec<ExcelScaleDiff>,
    pub preview_workers: Vec<ExcelPreviewWorker>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportExecutionOptions {
    pub import_month: bool,
    pub import_catalogs: bool,
    pub import_scales: bool,
    pub import_schema: bool,
    pub strategy: String, // "merge" | "replace"
    #[serde(default)]
    pub legacy_cuadro_area: Option<String>,
    #[serde(default)]
    pub expected_file_sha256: Option<String>,
}

impl Default for ImportExecutionOptions {
    fn default() -> Self {
        Self {
            import_month: true,
            import_catalogs: false,
            import_scales: false,
            import_schema: false,
            strategy: "replace".to_string(),
            legacy_cuadro_area: None,
            expected_file_sha256: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSheetMapping {
    pub sheet_name: String,
    pub target_period: String, // YYYY-MM
    pub selected: bool,
    pub replace_existing: bool,
    pub column_overrides: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub month_id: String,
    pub period: String,
    pub imported_workers: usize,
    pub catalogs_added: usize,
    pub scales_updated: usize,
    pub schema_added: usize,
    pub separators_skipped: usize,
    pub audit_items_created: usize,
    pub backup_path: Option<String>,
    pub row_errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExportScope {
    SingleMonth {
        #[serde(rename = "monthId")]
        month_id: String,
    },
    Range {
        #[serde(rename = "fromPeriod")]
        from_period: String,
        #[serde(rename = "toPeriod")]
        to_period: String,
    },
    FullYear {
        year: i32,
    },
    CleanTemplate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub id: String,
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
    pub integrity_ok: bool,
    pub verified_tables: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreBackupResult {
    pub restored_from_path: String,
    pub restored_sha256: String,
    pub safety_backup: BackupInfo,
    pub verified_tables: String,
    pub revoked_sessions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowStateConfig {
    pub width: u32,
    pub height: u32,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub maximized: bool,
}
