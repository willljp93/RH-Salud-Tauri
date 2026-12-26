use std::path::PathBuf;
use std::sync::Mutex;

use rh_core::audit::{list_audit_items, update_audit_status};
use rh_core::auth::{
    admin_delete_user, admin_reset_user_password, admin_save_user, bootstrap_admin,
    change_password, get_system_ui_settings, list_auth_audit_logs, list_login_profiles, list_users,
    login_session, logout_session, needs_first_run_setup, record_auth_audit, require_admin,
    require_password_changed, reset_password_with_recovery_code, save_system_ui_settings,
    update_own_avatar, validate_session,
};
use rh_core::db::{
    create_verified_backup, default_db_path, list_backups, open_database, restore_verified_backup,
};
use rh_core::error::{ErrorPayload, RhError};
use rh_core::excel::{
    analyze_xlsx_with_db, export_workbook_from_db, import_sheets_from_xlsx,
    import_workbook_with_options, preview_xlsx,
};
use rh_core::models::{
    AdminUserSaveInput, AdminUserSaveResult, ApprovedPosition, ApprovedPositionsOverview,
    AuditBatchResult, AuditItem, AuditStatus, AuthAuditEntry, BackupInfo, BootstrapResult,
    CatalogItem, ComparisonReport, DashboardFilter, DashboardSummaryResponse, DashboardWidget,
    ExcelSheetAnalysis, ExportScope, ImportExecutionOptions, ImportSheetMapping, ImportSummary,
    LoginUserProfile, MonthRecord, PasswordResetResult, RestoreBackupResult, SalaryScale,
    SchemaColumn, SessionInfo, SheetPreview, SystemUiSettings, UserAccount, WindowStateConfig,
    WorkerPageResult, WorkerQuery, WorkerRecord,
};
use rh_core::service::{
    apply_salary_scales_to_open_months, clear_month_with_backup, compare_months_from_db,
    compute_dashboard_summary, copy_month, create_empty_month, delete_approved_position,
    delete_catalog_item, delete_month_with_backup, delete_schema_column, delete_workers,
    get_approved_positions_overview, get_catalogs, get_dashboard_widgets, get_salary_scales,
    get_schema, get_window_state, list_approved_positions, list_months, list_workers_paginated,
    resequence_card_ids_for_year, reset_database_with_backup, save_approved_position,
    save_catalog_item, save_dashboard_widgets, save_salary_scale, save_schema_column,
    save_window_state, save_worker, set_month_closed,
};
use rusqlite::Connection;
use std::collections::BTreeMap;
use tauri::{Manager, PhysicalPosition, PhysicalSize, Position, Size, State, WindowEvent};

pub struct AppState {
    pub db_path: PathBuf,
    pub conn: Mutex<Connection>,
    pub active_token: Mutex<Option<String>>,
    pub window_bounds: Mutex<WindowStateConfig>,
}

fn map_err(err: RhError) -> ErrorPayload {
    err.into()
}

fn lock_conn<'a>(
    state: &'a State<'_, AppState>,
) -> Result<std::sync::MutexGuard<'a, Connection>, ErrorPayload> {
    state.conn.lock().map_err(|_| ErrorPayload {
        code: "LOCK_ERROR",
        message: "Error interno de bloqueo en SQLite.".into(),
    })
}

fn resolve_token(
    state: &State<'_, AppState>,
    token: Option<String>,
) -> Result<String, ErrorPayload> {
    if let Some(t) = token.filter(|s| !s.trim().is_empty()) {
        return Ok(t);
    }
    state
        .active_token
        .lock()
        .map_err(|_| ErrorPayload {
            code: "LOCK_ERROR",
            message: "Error interno de sesión.".into(),
        })?
        .clone()
        .ok_or_else(|| ErrorPayload {
            code: "UNAUTHORIZED",
            message: "Debe iniciar sesión primero.".into(),
        })
}

fn require_session_allow_pwd_change(
    state: &State<'_, AppState>,
    conn: &Connection,
    token: Option<String>,
) -> Result<UserAccount, ErrorPayload> {
    let tok = resolve_token(state, token)?;
    validate_session(conn, &tok).map_err(map_err)
}

fn require_session(
    state: &State<'_, AppState>,
    conn: &Connection,
    token: Option<String>,
) -> Result<UserAccount, ErrorPayload> {
    let user = require_session_allow_pwd_change(state, conn, token)?;
    require_password_changed(&user).map_err(map_err)?;
    Ok(user)
}

#[tauri::command]
fn get_app_info() -> serde_json::Value {
    serde_json::json!({
        "name": "RH Salud Tauri",
        "version": rh_core::models::APP_VERSION,
        "runtime": "tauri",
        "storage": "%LOCALAPPDATA%\\RH Salud Tauri\\rh_salud.sqlite"
    })
}

#[tauri::command]
fn check_first_run(state: State<'_, AppState>) -> Result<bool, ErrorPayload> {
    let conn = lock_conn(&state)?;
    needs_first_run_setup(&conn).map_err(map_err)
}

#[tauri::command]
fn cmd_bootstrap_admin(
    state: State<'_, AppState>,
    username: String,
    display_name: String,
    password: String,
) -> Result<BootstrapResult, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let res = bootstrap_admin(&conn, &username, &display_name, &password);
    let res = res.map_err(map_err)?;
    if let Ok(mut guard) = state.active_token.lock() {
        *guard = Some(res.session.token.clone());
    }
    Ok(res)
}

#[tauri::command]
fn cmd_login(
    state: State<'_, AppState>,
    username: String,
    password: String,
) -> Result<SessionInfo, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let session = login_session(&conn, &username, &password).map_err(map_err)?;
    if let Ok(mut guard) = state.active_token.lock() {
        *guard = Some(session.token.clone());
    }
    Ok(session)
}

#[tauri::command]
fn cmd_validate_session(
    state: State<'_, AppState>,
    token: Option<String>,
) -> Result<UserAccount, ErrorPayload> {
    let conn = lock_conn(&state)?;
    require_session_allow_pwd_change(&state, &conn, token)
}

#[tauri::command]
fn cmd_logout(state: State<'_, AppState>, token: Option<String>) -> Result<(), ErrorPayload> {
    let conn = lock_conn(&state)?;
    if let Ok(tok) = resolve_token(&state, token) {
        logout_session(&conn, &tok).map_err(map_err)?;
    }
    if let Ok(mut guard) = state.active_token.lock() {
        *guard = None;
    }
    Ok(())
}

#[tauri::command]
fn cmd_change_password(
    state: State<'_, AppState>,
    current_password: String,
    new_password: String,
    token: Option<String>,
) -> Result<PasswordResetResult, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let tok = resolve_token(&state, token)?;
    change_password(&conn, &tok, &current_password, &new_password).map_err(map_err)
}

#[tauri::command]
fn cmd_recover_password(
    state: State<'_, AppState>,
    username: String,
    recovery_code: String,
    new_password: String,
) -> Result<PasswordResetResult, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let res = reset_password_with_recovery_code(&conn, &username, &recovery_code, &new_password);
    res.map_err(map_err)
}

#[tauri::command]
fn cmd_list_users(
    state: State<'_, AppState>,
    token: Option<String>,
) -> Result<Vec<UserAccount>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    list_users(&conn, &actor).map_err(map_err)
}

#[tauri::command]
fn cmd_save_user(
    state: State<'_, AppState>,
    input: AdminUserSaveInput,
    token: Option<String>,
) -> Result<AdminUserSaveResult, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    admin_save_user(&conn, &actor, input).map_err(map_err)
}

#[tauri::command]
fn cmd_admin_reset_user_password(
    state: State<'_, AppState>,
    user_id: String,
    custom_temp_password: Option<String>,
    token: Option<String>,
) -> Result<AdminUserSaveResult, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    let res = admin_reset_user_password(&conn, &actor, &user_id, custom_temp_password);
    res.map_err(map_err)
}

#[tauri::command]
fn cmd_delete_user(
    state: State<'_, AppState>,
    user_id: String,
    token: Option<String>,
) -> Result<Vec<UserAccount>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    admin_delete_user(&conn, &actor, &user_id).map_err(map_err)
}

#[tauri::command]
fn cmd_list_login_profiles(
    state: State<'_, AppState>,
) -> Result<Vec<LoginUserProfile>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    list_login_profiles(&conn).map_err(map_err)
}

#[tauri::command]
fn cmd_update_own_avatar(
    state: State<'_, AppState>,
    avatar_data: Option<String>,
    token: Option<String>,
) -> Result<UserAccount, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let tok = resolve_token(&state, token)?;
    update_own_avatar(&conn, &tok, avatar_data).map_err(map_err)
}

#[tauri::command]
fn cmd_get_system_ui_settings(
    state: State<'_, AppState>,
) -> Result<SystemUiSettings, ErrorPayload> {
    let conn = lock_conn(&state)?;
    get_system_ui_settings(&conn).map_err(map_err)
}

#[tauri::command]
fn cmd_save_system_ui_settings(
    state: State<'_, AppState>,
    settings: SystemUiSettings,
    token: Option<String>,
) -> Result<SystemUiSettings, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    save_system_ui_settings(&conn, &actor, settings).map_err(map_err)
}

#[tauri::command]
fn cmd_list_auth_audit(
    state: State<'_, AppState>,
    limit: Option<usize>,
    token: Option<String>,
) -> Result<Vec<AuthAuditEntry>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    list_auth_audit_logs(&conn, &actor, limit.unwrap_or(50)).map_err(map_err)
}

#[tauri::command]
fn cmd_list_months(
    state: State<'_, AppState>,
    token: Option<String>,
) -> Result<Vec<MonthRecord>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let _actor = require_session(&state, &conn, token)?;
    list_months(&conn).map_err(map_err)
}

#[tauri::command]
fn cmd_create_month(
    state: State<'_, AppState>,
    period: String,
    label: String,
    token: Option<String>,
) -> Result<MonthRecord, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    create_empty_month(&conn, &actor, &period, &label).map_err(map_err)
}

#[tauri::command]
fn cmd_copy_month(
    state: State<'_, AppState>,
    source_month_id: String,
    target_period: String,
    target_label: String,
    token: Option<String>,
) -> Result<MonthRecord, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    copy_month(
        &mut conn,
        &actor,
        &source_month_id,
        &target_period,
        &target_label,
    )
    .map_err(map_err)
}

#[tauri::command]
fn cmd_set_month_closed(
    state: State<'_, AppState>,
    month_id: String,
    closed: bool,
    token: Option<String>,
) -> Result<Vec<MonthRecord>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    set_month_closed(&conn, &actor, &month_id, closed).map_err(map_err)
}

#[tauri::command]
fn cmd_delete_month(
    state: State<'_, AppState>,
    month_id: String,
    typed_confirmation: Option<String>,
    token: Option<String>,
) -> Result<BackupInfo, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    delete_month_with_backup(
        &mut conn,
        &state.db_path,
        &actor,
        &month_id,
        typed_confirmation.as_deref(),
    )
    .map_err(map_err)
}

#[tauri::command]
fn cmd_clear_month(
    state: State<'_, AppState>,
    month_id: String,
    typed_confirmation: String,
    token: Option<String>,
) -> Result<BackupInfo, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    clear_month_with_backup(
        &mut conn,
        &state.db_path,
        &actor,
        &month_id,
        &typed_confirmation,
    )
    .map_err(map_err)
}

#[tauri::command]
fn cmd_list_workers(
    state: State<'_, AppState>,
    query: WorkerQuery,
    token: Option<String>,
) -> Result<WorkerPageResult, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let _actor = require_session(&state, &conn, token)?;
    list_workers_paginated(&conn, query).map_err(map_err)
}

#[tauri::command]
fn cmd_save_worker(
    state: State<'_, AppState>,
    worker: WorkerRecord,
    token: Option<String>,
) -> Result<WorkerRecord, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    save_worker(&mut conn, &actor, worker).map_err(map_err)
}

#[tauri::command]
fn cmd_delete_workers(
    state: State<'_, AppState>,
    month_id: String,
    ids: Vec<String>,
    token: Option<String>,
) -> Result<usize, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    delete_workers(&mut conn, &actor, &month_id, &ids).map_err(map_err)
}

#[tauri::command]
fn cmd_get_schema(
    state: State<'_, AppState>,
    token: Option<String>,
) -> Result<Vec<SchemaColumn>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let _actor = require_session(&state, &conn, token)?;
    get_schema(&conn).map_err(map_err)
}

#[tauri::command]
fn cmd_save_schema_column(
    state: State<'_, AppState>,
    col: SchemaColumn,
    token: Option<String>,
) -> Result<Vec<SchemaColumn>, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    save_schema_column(&mut conn, &actor, col).map_err(map_err)
}

#[tauri::command]
fn cmd_delete_schema_column(
    state: State<'_, AppState>,
    key: String,
    token: Option<String>,
) -> Result<Vec<SchemaColumn>, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    delete_schema_column(&mut conn, &actor, &key).map_err(map_err)
}

#[tauri::command]
fn cmd_get_catalogs(
    state: State<'_, AppState>,
    token: Option<String>,
) -> Result<Vec<CatalogItem>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let _actor = require_session(&state, &conn, token)?;
    get_catalogs(&conn).map_err(map_err)
}

#[tauri::command]
fn cmd_save_catalog_item(
    state: State<'_, AppState>,
    item: CatalogItem,
    token: Option<String>,
) -> Result<Vec<CatalogItem>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    save_catalog_item(&conn, &actor, item).map_err(map_err)
}

#[tauri::command]
fn cmd_delete_catalog_item(
    state: State<'_, AppState>,
    id: String,
    token: Option<String>,
) -> Result<Vec<CatalogItem>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    delete_catalog_item(&conn, &actor, &id).map_err(map_err)
}

#[tauri::command]
fn cmd_get_salary_scales(
    state: State<'_, AppState>,
    token: Option<String>,
) -> Result<Vec<SalaryScale>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let _actor = require_session(&state, &conn, token)?;
    get_salary_scales(&conn).map_err(map_err)
}

#[tauri::command]
fn cmd_save_salary_scale(
    state: State<'_, AppState>,
    scale: SalaryScale,
    token: Option<String>,
) -> Result<Vec<SalaryScale>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    save_salary_scale(&conn, &actor, scale).map_err(map_err)
}

#[tauri::command]
fn cmd_recalculate_open_scales(
    state: State<'_, AppState>,
    token: Option<String>,
) -> Result<usize, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    apply_salary_scales_to_open_months(&mut conn, &actor).map_err(map_err)
}

#[tauri::command]
fn cmd_get_audit_items(
    state: State<'_, AppState>,
    month_id: Option<String>,
    token: Option<String>,
) -> Result<Vec<AuditItem>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let _actor = require_session(&state, &conn, token)?;
    list_audit_items(&conn, month_id.as_deref()).map_err(map_err)
}

#[tauri::command]
fn cmd_update_audit_status(
    state: State<'_, AppState>,
    ids: Vec<String>,
    status: AuditStatus,
    token: Option<String>,
) -> Result<AuditBatchResult, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    update_audit_status(&mut conn, &actor, &ids, status).map_err(map_err)
}

#[tauri::command]
fn cmd_get_dashboard_widgets(
    state: State<'_, AppState>,
    token: Option<String>,
) -> Result<Vec<DashboardWidget>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let _actor = require_session(&state, &conn, token)?;
    get_dashboard_widgets(&conn).map_err(map_err)
}

#[tauri::command]
fn cmd_save_dashboard_widgets(
    state: State<'_, AppState>,
    widgets: Vec<DashboardWidget>,
    token: Option<String>,
) -> Result<Vec<DashboardWidget>, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    save_dashboard_widgets(&mut conn, &actor, widgets).map_err(map_err)
}

#[tauri::command]
fn cmd_get_dashboard_summary(
    state: State<'_, AppState>,
    month_id: String,
    filter: Option<DashboardFilter>,
    token: Option<String>,
) -> Result<DashboardSummaryResponse, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let _actor = require_session(&state, &conn, token)?;
    compute_dashboard_summary(&conn, &month_id, filter).map_err(map_err)
}

#[tauri::command]
fn cmd_compare_months(
    state: State<'_, AppState>,
    base_month_id: String,
    target_month_id: String,
    token: Option<String>,
) -> Result<ComparisonReport, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let _actor = require_session(&state, &conn, token)?;
    compare_months_from_db(&conn, &base_month_id, &target_month_id).map_err(map_err)
}

#[tauri::command]
fn cmd_list_backups(
    state: State<'_, AppState>,
    token: Option<String>,
) -> Result<Vec<BackupInfo>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    require_admin(&actor).map_err(map_err)?;
    list_backups(&conn).map_err(map_err)
}

#[tauri::command]
fn cmd_create_backup(
    state: State<'_, AppState>,
    token: Option<String>,
) -> Result<BackupInfo, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    require_admin(&actor).map_err(map_err)?;
    create_verified_backup(&conn, &state.db_path).map_err(map_err)
}

#[tauri::command]
fn cmd_preview_excel(
    state: State<'_, AppState>,
    file_path: String,
    token: Option<String>,
) -> Result<Vec<SheetPreview>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    require_admin(&actor).map_err(map_err)?;
    preview_xlsx(&PathBuf::from(file_path)).map_err(map_err)
}

#[tauri::command]
fn cmd_analyze_excel(
    state: State<'_, AppState>,
    file_path: String,
    overrides_by_sheet: Option<BTreeMap<String, BTreeMap<String, String>>>,
    token: Option<String>,
) -> Result<Vec<ExcelSheetAnalysis>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    require_admin(&actor).map_err(map_err)?;
    analyze_xlsx_with_db(
        &conn,
        &PathBuf::from(file_path),
        overrides_by_sheet.as_ref(),
    )
    .map_err(map_err)
}

#[tauri::command]
fn cmd_import_excel(
    state: State<'_, AppState>,
    file_path: String,
    mappings: Vec<ImportSheetMapping>,
    token: Option<String>,
) -> Result<Vec<ImportSummary>, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    import_sheets_from_xlsx(
        &mut conn,
        &state.db_path,
        &actor,
        &PathBuf::from(file_path),
        mappings,
    )
    .map_err(map_err)
}

#[tauri::command]
fn cmd_import_excel_with_options(
    state: State<'_, AppState>,
    file_path: String,
    mappings: Vec<ImportSheetMapping>,
    options: ImportExecutionOptions,
    token: Option<String>,
) -> Result<Vec<ImportSummary>, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    import_workbook_with_options(
        &mut conn,
        &state.db_path,
        &actor,
        &PathBuf::from(file_path),
        mappings,
        options,
    )
    .map_err(map_err)
}

#[tauri::command]
fn cmd_resequence_card_ids(
    state: State<'_, AppState>,
    year: i32,
    token: Option<String>,
) -> Result<usize, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    resequence_card_ids_for_year(&mut conn, &actor, year).map_err(map_err)
}

#[tauri::command]
fn cmd_list_approved_positions(
    state: State<'_, AppState>,
    year: i32,
    token: Option<String>,
) -> Result<Vec<ApprovedPosition>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let _actor = require_session(&state, &conn, token)?;
    list_approved_positions(&conn, year).map_err(map_err)
}

#[tauri::command]
fn cmd_save_approved_position(
    state: State<'_, AppState>,
    item: ApprovedPosition,
    token: Option<String>,
) -> Result<Vec<ApprovedPosition>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    save_approved_position(&conn, &actor, item).map_err(map_err)
}

#[tauri::command]
fn cmd_delete_approved_position(
    state: State<'_, AppState>,
    id: String,
    year: i32,
    token: Option<String>,
) -> Result<Vec<ApprovedPosition>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    delete_approved_position(&conn, &actor, &id, year).map_err(map_err)
}

#[tauri::command]
fn cmd_get_approved_positions_overview(
    state: State<'_, AppState>,
    year: i32,
    month_id: Option<String>,
    token: Option<String>,
) -> Result<ApprovedPositionsOverview, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let _actor = require_session(&state, &conn, token)?;
    get_approved_positions_overview(&conn, year, month_id.as_deref()).map_err(map_err)
}

#[tauri::command]
fn cmd_get_window_state(
    state: State<'_, AppState>,
) -> Result<Option<WindowStateConfig>, ErrorPayload> {
    let conn = lock_conn(&state)?;
    get_window_state(&conn).map_err(map_err)
}

#[tauri::command]
fn cmd_save_window_state(
    state: State<'_, AppState>,
    window_state: WindowStateConfig,
) -> Result<(), ErrorPayload> {
    let conn = lock_conn(&state)?;
    if let Ok(mut guard) = state.window_bounds.lock() {
        *guard = window_state.clone();
    }
    save_window_state(&conn, &window_state).map_err(map_err)
}

#[tauri::command]
fn cmd_export_excel(
    state: State<'_, AppState>,
    output_path: String,
    scope: ExportScope,
    token: Option<String>,
) -> Result<usize, ErrorPayload> {
    let conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    let path = PathBuf::from(output_path);
    let res = export_workbook_from_db(&conn, &actor, &path, scope);
    res.map_err(map_err)
}

#[tauri::command]
fn cmd_restore_backup(
    state: State<'_, AppState>,
    backup_path: String,
    expected_sha256: Option<String>,
    typed_confirmation: String,
    token: Option<String>,
) -> Result<RestoreBackupResult, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    require_admin(&actor).map_err(map_err)?;
    if typed_confirmation.trim() != "RESTAURAR RESPALDO" {
        return Err(ErrorPayload {
            code: "VALIDATION",
            message: "Escriba exactamente 'RESTAURAR RESPALDO' para confirmar.".into(),
        });
    }
    let res = restore_verified_backup(
        &mut conn,
        &state.db_path,
        &PathBuf::from(backup_path),
        expected_sha256.as_deref(),
    )
    .map_err(map_err)?;
    let detail = format!(
        "Restaurado respaldo '{}' (previo: '{}', {} sesiones revocadas).",
        res.restored_from_path, res.safety_backup.path, res.revoked_sessions
    );
    let _ = record_auth_audit(
        &conn,
        "backup_restore",
        &actor.username,
        Some(&actor.id),
        true,
        &detail,
    );
    if let Ok(mut guard) = state.active_token.lock() {
        *guard = None;
    }
    Ok(res)
}

#[tauri::command]
fn cmd_danger_reset_database(
    state: State<'_, AppState>,
    typed_confirmation: String,
    token: Option<String>,
) -> Result<BackupInfo, ErrorPayload> {
    let mut conn = lock_conn(&state)?;
    let actor = require_session(&state, &conn, token)?;
    let res = reset_database_with_backup(&mut conn, &state.db_path, &actor, &typed_confirmation);
    res.map_err(map_err)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let db_path = default_db_path().expect("No se pudo inicializar ruta en %LOCALAPPDATA%");
    let conn = open_database(&db_path).expect("No se pudo abrir base SQLite");
    let initial_bounds = get_window_state(&conn)
        .ok()
        .flatten()
        .unwrap_or(WindowStateConfig {
            width: 1366,
            height: 768,
            x: None,
            y: None,
            maximized: true,
        });

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            db_path,
            conn: Mutex::new(conn),
            active_token: Mutex::new(None),
            window_bounds: Mutex::new(initial_bounds),
        })
        .setup(|app| {
            if let Some(win) = app.get_webview_window("main") {
                let bounds_opt = {
                    let state = app.state::<AppState>();
                    let guard = state.window_bounds.lock();
                    guard.ok().map(|b| b.clone())
                };
                if let Some(bounds) = bounds_opt {
                    if bounds.maximized {
                        let _ = win.maximize();
                    } else {
                        let _ = win.unmaximize();
                        let w = bounds.width.max(1024);
                        let h = bounds.height.max(640);
                        let _ = win.set_size(Size::Physical(PhysicalSize {
                            width: w,
                            height: h,
                        }));
                        if let (Some(x), Some(y)) = (bounds.x, bounds.y) {
                            let _ = win.set_position(Position::Physical(PhysicalPosition { x, y }));
                        }
                    }
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            let state = window.state::<AppState>();
            match event {
                WindowEvent::Resized(size) => {
                    let is_max = window.is_maximized().unwrap_or(false);
                    if let Ok(mut bounds) = state.window_bounds.lock() {
                        bounds.maximized = is_max;
                        if !is_max && size.width >= 600 && size.height >= 400 {
                            bounds.width = size.width;
                            bounds.height = size.height;
                        }
                    }
                }
                WindowEvent::Moved(pos) => {
                    if window.is_maximized().unwrap_or(false) {
                        return;
                    }
                    if let Ok(mut bounds) = state.window_bounds.lock() {
                        bounds.x = Some(pos.x);
                        bounds.y = Some(pos.y);
                    }
                }
                WindowEvent::CloseRequested { .. } => {
                    let is_max = window.is_maximized().unwrap_or(false);
                    let snapshot = state.window_bounds.lock().ok().map(|mut b| {
                        b.maximized = is_max;
                        b.clone()
                    });
                    if let (Some(cfg), Ok(conn)) = (snapshot, state.conn.lock()) {
                        let _ = save_window_state(&conn, &cfg);
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_app_info,
            check_first_run,
            cmd_bootstrap_admin,
            cmd_login,
            cmd_validate_session,
            cmd_logout,
            cmd_change_password,
            cmd_recover_password,
            cmd_list_users,
            cmd_save_user,
            cmd_admin_reset_user_password,
            cmd_delete_user,
            cmd_list_login_profiles,
            cmd_update_own_avatar,
            cmd_get_system_ui_settings,
            cmd_save_system_ui_settings,
            cmd_list_auth_audit,
            cmd_list_months,
            cmd_create_month,
            cmd_copy_month,
            cmd_set_month_closed,
            cmd_delete_month,
            cmd_clear_month,
            cmd_list_workers,
            cmd_save_worker,
            cmd_delete_workers,
            cmd_resequence_card_ids,
            cmd_get_schema,
            cmd_save_schema_column,
            cmd_delete_schema_column,
            cmd_get_catalogs,
            cmd_save_catalog_item,
            cmd_delete_catalog_item,
            cmd_list_approved_positions,
            cmd_save_approved_position,
            cmd_delete_approved_position,
            cmd_get_approved_positions_overview,
            cmd_get_salary_scales,
            cmd_save_salary_scale,
            cmd_recalculate_open_scales,
            cmd_get_audit_items,
            cmd_update_audit_status,
            cmd_get_dashboard_widgets,
            cmd_save_dashboard_widgets,
            cmd_get_dashboard_summary,
            cmd_compare_months,
            cmd_list_backups,
            cmd_create_backup,
            cmd_restore_backup,
            cmd_preview_excel,
            cmd_analyze_excel,
            cmd_import_excel,
            cmd_import_excel_with_options,
            cmd_export_excel,
            cmd_get_window_state,
            cmd_save_window_state,
            cmd_danger_reset_database
        ])
        .run(tauri::generate_context!())
        .expect("Error ejecutando RH Salud Tauri");
}
