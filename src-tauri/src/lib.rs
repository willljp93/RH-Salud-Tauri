use std::path::PathBuf;
use std::sync::Mutex;

use rh_core::audit::save_audit_items;
use rh_core::auth::{
    bootstrap_admin, change_password_with_recovery, login, needs_first_run_setup, require_admin,
    require_can_export, reset_password_with_recovery_code,
};
use rh_core::db::{create_verified_backup, default_db_path, open_database};
use rh_core::error::ErrorPayload;
use rh_core::excel::{export_months_to_xlsx, parse_sheet_rows, preview_xlsx};
use rh_core::models::{
    BackupInfo, ImportSheetMapping, ImportSummary, MonthRecord, SheetPreview, UserAccount,
    WorkerRecord,
};
use rh_core::service::{
    apply_salary_scales_to_open_months, copy_month, create_empty_month,
    ensure_danger_confirmation,
};
use rusqlite::{params, Connection};
use tauri::State;

pub struct AppState {
    pub db_path: PathBuf,
    pub conn: Mutex<Connection>,
    pub current_user: Mutex<Option<UserAccount>>,
}

fn map_err(err: rh_core::error::RhError) -> ErrorPayload {
    err.into()
}

fn require_session(state: &State<'_, AppState>) -> Result<UserAccount, ErrorPayload> {
    state
        .current_user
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
    let conn = state.conn.lock().map_err(|_| ErrorPayload {
        code: "LOCK_ERROR",
        message: "Error de bloqueo de base de datos.".into(),
    })?;
    needs_first_run_setup(&conn).map_err(map_err)
}

#[tauri::command]
fn cmd_bootstrap_admin(
    state: State<'_, AppState>,
    username: String,
    display_name: String,
    password: String,
) -> Result<UserAccount, ErrorPayload> {
    let conn = state.conn.lock().map_err(|_| ErrorPayload {
        code: "LOCK_ERROR",
        message: "Error de bloqueo.".into(),
    })?;
    let user = bootstrap_admin(&conn, &username, &display_name, &password).map_err(map_err)?;
    *state.current_user.lock().unwrap() = Some(user.clone());
    Ok(user)
}

#[tauri::command]
fn cmd_login(
    state: State<'_, AppState>,
    username: String,
    password: String,
) -> Result<UserAccount, ErrorPayload> {
    let conn = state.conn.lock().map_err(|_| ErrorPayload {
        code: "LOCK_ERROR",
        message: "Error de bloqueo.".into(),
    })?;
    let user = login(&conn, &username, &password).map_err(map_err)?;
    *state.current_user.lock().unwrap() = Some(user.clone());
    Ok(user)
}

#[tauri::command]
fn cmd_logout(state: State<'_, AppState>) {
    if let Ok(mut guard) = state.current_user.lock() {
        *guard = None;
    }
}

#[tauri::command]
fn cmd_change_password_first_use(
    state: State<'_, AppState>,
    new_password: String,
) -> Result<String, ErrorPayload> {
    let user = require_session(&state)?;
    let conn = state.conn.lock().unwrap();
    let code = change_password_with_recovery(&conn, &user.id, &new_password).map_err(map_err)?;
    let mut updated = user;
    updated.must_change_password = false;
    *state.current_user.lock().unwrap() = Some(updated);
    Ok(code)
}

#[tauri::command]
fn cmd_recover_password(
    state: State<'_, AppState>,
    username: String,
    recovery_code: String,
    new_password: String,
) -> Result<(), ErrorPayload> {
    let conn = state.conn.lock().unwrap();
    reset_password_with_recovery_code(&conn, &username, &recovery_code, &new_password)
        .map_err(map_err)
}

#[tauri::command]
fn cmd_list_months(state: State<'_, AppState>) -> Result<Vec<MonthRecord>, ErrorPayload> {
    let _user = require_session(&state)?;
    let conn = state.conn.lock().unwrap();
    let mut stmt = conn
        .prepare("SELECT month_id, period, label, closed, source_note, created_at, updated_at FROM months ORDER BY period DESC")
        .map_err(|e| map_err(e.into()))?;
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
        })
        .map_err(|e| map_err(e.into()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| map_err(e.into()))?;
    Ok(rows)
}

#[tauri::command]
fn cmd_create_month(
    state: State<'_, AppState>,
    period: String,
    label: String,
) -> Result<MonthRecord, ErrorPayload> {
    let user = require_session(&state)?;
    let conn = state.conn.lock().unwrap();
    create_empty_month(&conn, &user, &period, &label).map_err(map_err)
}

#[tauri::command]
fn cmd_copy_month(
    state: State<'_, AppState>,
    source_month_id: String,
    target_period: String,
    target_label: String,
) -> Result<MonthRecord, ErrorPayload> {
    let user = require_session(&state)?;
    let mut conn = state.conn.lock().unwrap();
    copy_month(&mut conn, &user, &source_month_id, &target_period, &target_label).map_err(map_err)
}

#[tauri::command]
fn cmd_create_backup(state: State<'_, AppState>) -> Result<BackupInfo, ErrorPayload> {
    let user = require_session(&state)?;
    require_admin(&user).map_err(map_err)?;
    let conn = state.conn.lock().unwrap();
    create_verified_backup(&conn, &state.db_path).map_err(map_err)
}

#[tauri::command]
fn cmd_preview_excel(
    state: State<'_, AppState>,
    file_path: String,
) -> Result<Vec<SheetPreview>, ErrorPayload> {
    let user = require_session(&state)?;
    require_admin(&user).map_err(map_err)?;
    preview_xlsx(&PathBuf::from(file_path)).map_err(map_err)
}

#[tauri::command]
fn cmd_import_excel(
    state: State<'_, AppState>,
    file_path: String,
    mappings: Vec<ImportSheetMapping>,
) -> Result<Vec<ImportSummary>, ErrorPayload> {
    let user = require_session(&state)?;
    require_admin(&user).map_err(map_err)?;

    let conn = state.conn.lock().unwrap();
    let backup = create_verified_backup(&conn, &state.db_path).map_err(map_err)?;

    let mut wb = calamine::open_workbook_auto(&file_path).map_err(|e| ErrorPayload {
        code: "EXCEL_READ_ERROR",
        message: e.to_string(),
    })?;
    use calamine::Reader;

    let mut summaries = Vec::new();
    for map in mappings.into_iter().filter(|m| m.selected) {
        let range = wb.worksheet_range(&map.sheet_name).map_err(|e| ErrorPayload {
            code: "EXCEL_READ_ERROR",
            message: format!("Hoja '{}': {e}", map.sheet_name),
        })?;
        let rows: Vec<Vec<calamine::Data>> = range.rows().map(|r| r.to_vec()).collect();
        let month_id = format!("m-{}", uuid::Uuid::new_v4());
        let parsed = parse_sheet_rows(&month_id, &rows);
        let now = chrono::Utc::now().to_rfc3339();

        let tx = conn.unchecked_transaction().map_err(|e| map_err(e.into()))?;
        if map.replace_existing {
            tx.execute("DELETE FROM months WHERE period = ?1", params![map.target_period])
                .map_err(|e| map_err(e.into()))?;
        }
        tx.execute(
            "INSERT INTO months (month_id, period, label, closed, source_note, created_at, updated_at)
             VALUES (?1, ?2, ?3, 0, ?4, ?5, ?5)",
            params![
                month_id,
                map.target_period,
                map.sheet_name,
                format!("Importado desde Excel ({})", map.sheet_name),
                now
            ],
        )
        .map_err(|e| map_err(e.into()))?;

        for w in &parsed.workers {
            tx.execute(
                "INSERT INTO workers (
                    id, month_id, row_order, estamento, nombre, categoria, grupo, ci, cargo,
                    vinculo, plaza_ocupada, en_mision, excel_total_cents, fields_json,
                    calculated_total_cents, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                params![
                    w.id,
                    month_id,
                    w.row_order,
                    w.estamento,
                    w.nombre,
                    w.categoria,
                    w.grupo,
                    w.ci,
                    w.cargo,
                    w.vinculo,
                    w.plaza_ocupada as i64,
                    w.en_mision as i64,
                    w.excel_total_cents.map(|m| m.0),
                    serde_json::to_string(&w.fields).unwrap_or_else(|_| "{}".into()),
                    w.calculated_total_cents.0,
                    now
                ],
            )
            .map_err(|e| map_err(e.into()))?;
        }
        save_audit_items(&tx, &parsed.audit_items).map_err(map_err)?;
        tx.commit().map_err(|e| map_err(e.into()))?;

        summaries.push(ImportSummary {
            month_id,
            period: map.target_period,
            imported_workers: parsed.workers.len(),
            separators_skipped: parsed.separators_skipped,
            audit_items_created: parsed.audit_items.len(),
            backup_path: Some(backup.path.clone()),
        });
    }

    Ok(summaries)
}

#[tauri::command]
fn cmd_export_excel(
    state: State<'_, AppState>,
    output_path: String,
    sheets: Vec<(MonthRecord, Vec<WorkerRecord>)>,
) -> Result<(), ErrorPayload> {
    let user = require_session(&state)?;
    require_can_export(&user).map_err(map_err)?;
    export_months_to_xlsx(&PathBuf::from(output_path), &sheets).map_err(map_err)
}

#[tauri::command]
fn cmd_recalculate_open_scales(state: State<'_, AppState>) -> Result<usize, ErrorPayload> {
    let user = require_session(&state)?;
    let mut conn = state.conn.lock().unwrap();
    apply_salary_scales_to_open_months(&mut conn, &user).map_err(map_err)
}

#[tauri::command]
fn cmd_danger_reset_database(
    state: State<'_, AppState>,
    typed_confirmation: String,
) -> Result<BackupInfo, ErrorPayload> {
    let user = require_session(&state)?;
    ensure_danger_confirmation(&user, "RESTABLECER BASE", &typed_confirmation).map_err(map_err)?;
    let conn = state.conn.lock().unwrap();
    let backup = create_verified_backup(&conn, &state.db_path).map_err(map_err)?;
    conn.execute_batch("DELETE FROM audit_items; DELETE FROM workers; DELETE FROM months;")
        .map_err(|e| map_err(e.into()))?;
    Ok(backup)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let db_path = default_db_path().expect("No se pudo inicializar ruta en %LOCALAPPDATA%");
    let conn = open_database(&db_path).expect("No se pudo abrir base SQLite");

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            db_path,
            conn: Mutex::new(conn),
            current_user: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            get_app_info,
            check_first_run,
            cmd_bootstrap_admin,
            cmd_login,
            cmd_logout,
            cmd_change_password_first_use,
            cmd_recover_password,
            cmd_list_months,
            cmd_create_month,
            cmd_copy_month,
            cmd_create_backup,
            cmd_preview_excel,
            cmd_import_excel,
            cmd_export_excel,
            cmd_recalculate_open_scales,
            cmd_danger_reset_database
        ])
        .run(tauri::generate_context!())
        .expect("Error ejecutando RH Salud Tauri");
}
