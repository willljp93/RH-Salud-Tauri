use chrono::Utc;
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{RhError, RhResult};
use crate::models::{BackupInfo, ESTAMENTOS};

/// Ruta oficial en `%LOCALAPPDATA%\RH Salud Tauri\rh_salud.sqlite`.
/// No migra desde `%APPDATA%`.
pub fn default_db_path() -> RhResult<PathBuf> {
    let base = dirs::data_local_dir().ok_or_else(|| {
        RhError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "No se pudo determinar %LOCALAPPDATA%.",
        ))
    })?;
    let dir = base.join("RH Salud Tauri");
    fs::create_dir_all(&dir)?;
    Ok(dir.join("rh_salud.sqlite"))
}

pub fn default_backup_dir(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .map(|p| p.join("backups"))
        .unwrap_or_else(|| PathBuf::from("backups"))
}

pub fn open_database(path: &Path) -> RhResult<Connection> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )?;
    run_migrations(&conn)?;
    Ok(conn)
}

/// Migraciones aditivas y seguras: nunca borra datos del usuario.
pub fn run_migrations(conn: &Connection) -> RhResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            description TEXT NOT NULL,
            applied_at TEXT NOT NULL
        );",
    )?;

    let current: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |r| r.get(0),
    )?;

    if current < 1 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS users (
                id TEXT PRIMARY KEY,
                username TEXT NOT NULL UNIQUE,
                display_name TEXT NOT NULL,
                role TEXT NOT NULL CHECK(role IN ('admin', 'reader')),
                password_hash TEXT NOT NULL,
                recovery_code_hash TEXT,
                can_export INTEGER NOT NULL DEFAULT 0,
                must_change_password INTEGER NOT NULL DEFAULT 1,
                active INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS months (
                month_id TEXT PRIMARY KEY,
                period TEXT NOT NULL UNIQUE,
                label TEXT NOT NULL,
                closed INTEGER NOT NULL DEFAULT 0,
                source_note TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS app_state (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS schema_columns (
                key TEXT PRIMARY KEY,
                label TEXT NOT NULL,
                field_type TEXT NOT NULL,
                note TEXT NOT NULL DEFAULT '',
                sort_order INTEGER NOT NULL,
                visible INTEGER NOT NULL DEFAULT 1,
                sums_to_total INTEGER NOT NULL DEFAULT 0,
                excel_col TEXT,
                required INTEGER NOT NULL DEFAULT 0,
                unique_in_month INTEGER NOT NULL DEFAULT 0,
                default_value TEXT,
                catalog_key TEXT,
                formula TEXT,
                format TEXT,
                width INTEGER NOT NULL DEFAULT 120,
                editable_by_role TEXT NOT NULL DEFAULT 'admin',
                exportable INTEGER NOT NULL DEFAULT 1,
                locked_base INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS catalogs (
                id TEXT PRIMARY KEY,
                catalog_key TEXT NOT NULL,
                code TEXT NOT NULL,
                label TEXT NOT NULL,
                sort_order INTEGER NOT NULL,
                active INTEGER NOT NULL DEFAULT 1,
                UNIQUE(catalog_key, label)
            );

            CREATE TABLE IF NOT EXISTS salary_scales (
                grupo TEXT PRIMARY KEY,
                salario_escala_cents INTEGER NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                sort_order INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS workers (
                id TEXT PRIMARY KEY,
                month_id TEXT NOT NULL,
                row_order INTEGER NOT NULL DEFAULT 0,
                estamento TEXT NOT NULL,
                nombre TEXT NOT NULL,
                categoria TEXT NOT NULL DEFAULT '',
                grupo TEXT NOT NULL DEFAULT '',
                ci TEXT NOT NULL,
                cargo TEXT NOT NULL DEFAULT '',
                vinculo TEXT NOT NULL DEFAULT 'Plantilla',
                plaza_ocupada INTEGER NOT NULL DEFAULT 1,
                en_mision INTEGER NOT NULL DEFAULT 0,
                excel_total_cents INTEGER,
                fields_json TEXT NOT NULL DEFAULT '{}',
                calculated_total_cents INTEGER NOT NULL DEFAULT 0,
                updated_at TEXT NOT NULL,
                FOREIGN KEY(month_id) REFERENCES months(month_id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_workers_month ON workers(month_id);
            CREATE INDEX IF NOT EXISTS idx_workers_ci ON workers(ci);

            CREATE TABLE IF NOT EXISTS audit_items (
                id TEXT PRIMARY KEY,
                month_id TEXT NOT NULL,
                worker_id TEXT,
                worker_name TEXT NOT NULL,
                ci TEXT NOT NULL DEFAULT '',
                kind TEXT NOT NULL,
                severity TEXT NOT NULL CHECK(severity IN ('error', 'warning', 'info')),
                message TEXT NOT NULL,
                field_key TEXT,
                current_value TEXT NOT NULL DEFAULT '',
                suggested_value TEXT,
                status TEXT NOT NULL CHECK(status IN ('open', 'applied', 'ignored')) DEFAULT 'open',
                created_at TEXT NOT NULL,
                FOREIGN KEY(month_id) REFERENCES months(month_id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_audit_month ON audit_items(month_id);

            CREATE TABLE IF NOT EXISTS dashboard_widgets (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL CHECK(kind IN ('kpi', 'chart')),
                title TEXT NOT NULL,
                subtitle TEXT NOT NULL DEFAULT '',
                metric TEXT NOT NULL,
                column_key TEXT NOT NULL,
                group_by TEXT,
                chart_type TEXT,
                sort_order INTEGER NOT NULL
            );",
        )?;

        seed_default_schema_and_catalogs(&tx)?;

        tx.execute(
            "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
            params![1_i64, "Esquema inicial RH Salud Tauri v1", Utc::now().to_rfc3339()],
        )?;
        tx.commit()?;
    }

    Ok(())
}

/// Siembra únicamente metadatos estructurales (esquema fijo, catálogos base y escalas vacías/referencia).
/// Nunca siembra trabajadores demo ni usuarios ni contraseñas prellenadas.
fn seed_default_schema_and_catalogs(conn: &Connection) -> RhResult<()> {
    let base_cols: Vec<(
        &str,
        &str,
        &str,
        &str,
        i64,
        i64,
        i64,
        Option<&str>,
        i64,
        i64,
        Option<&str>,
        i64,
        i64,
        i64,
    )> = vec![
        ("nombre", "Nombre y apellidos", "text", "Columna A Excel", 10, 1, 0, Some("A"), 1, 0, None, 220, 1, 1),
        ("categoria", "Cat.", "catalog", "Categoría ocupacional (C,T,S,O,A)", 20, 1, 0, Some("B"), 1, 0, Some("categorias"), 72, 1, 1),
        ("grupo", "Grupo", "catalog", "Grupo escala romana IV–XXV", 30, 1, 0, Some("C"), 1, 0, Some("grupos"), 80, 1, 1),
        ("ci", "CI", "ci11", "Carnet de identidad (11 dígitos)", 40, 1, 0, Some("D"), 1, 1, None, 130, 1, 1),
        ("cargo", "Cargo actual", "catalog", "Columna E Excel", 50, 1, 0, Some("E"), 1, 0, Some("cargos"), 200, 1, 1),
        ("estamento", "Estamento", "catalog", "Definido por separador de sección", 55, 1, 0, None, 1, 0, Some("estamentos"), 155, 1, 1),
        ("vinculo", "Vínculo", "catalog", "Plantilla / Pluriempleo / Contrato Determinado", 58, 1, 0, None, 1, 0, Some("vinculos"), 150, 1, 1),
        ("sal_escala", "Sal. Escala", "money", "Columna F Excel (desde escala salarial)", 60, 1, 1, Some("F"), 0, 0, None, 120, 1, 1),
        ("antig_anios", "Antig. años", "integer", "Columna G Excel (oculta por defecto)", 70, 0, 0, Some("G"), 0, 0, None, 95, 1, 0),
        ("antiguedad", "Antigüedad", "money", "Columna H Excel", 80, 1, 1, Some("H"), 0, 0, None, 115, 1, 1),
        ("antig_1", "Antigüedad 1", "money", "Columna I sin encabezado (renombrable)", 90, 1, 1, Some("I"), 0, 0, None, 110, 1, 0),
        ("antig_2", "Antigüedad 2", "money", "Columna J sin encabezado (renombrable)", 100, 1, 1, Some("J"), 0, 0, None, 110, 1, 0),
        ("antig_3", "Antigüedad 3", "money", "Columna K sin encabezado (renombrable)", 110, 1, 1, Some("K"), 0, 0, None, 110, 1, 0),
        ("antig_4", "Antigüedad 4", "money", "Columna L sin encabezado (renombrable)", 120, 1, 1, Some("L"), 0, 0, None, 110, 1, 0),
        ("cond_laborables", "Cond. Laborables", "money", "Columna M Excel", 130, 1, 1, Some("M"), 0, 0, None, 125, 1, 0),
        ("cond_especiales", "Cond. Especiales", "money", "Columna N Excel", 140, 1, 1, Some("N"), 0, 0, None, 125, 1, 0),
        ("sium", "SIUM", "money", "Columna O Excel (oculta, suma al total)", 150, 0, 1, Some("O"), 0, 0, None, 105, 1, 0),
        ("maestria", "Maestría", "money", "Columna P Excel", 160, 1, 1, Some("P"), 0, 0, None, 105, 1, 0),
        ("cat_docente", "Cat. Docente", "money", "Columna Q Excel", 170, 1, 1, Some("Q"), 0, 0, None, 110, 1, 0),
        ("prov_r", "Provisional R", "money", "Columna R sin encabezado (renombrable)", 180, 1, 1, Some("R"), 0, 0, None, 110, 1, 0),
        ("prov_s", "Provisional S", "money", "Columna S sin encabezado (renombrable)", 190, 1, 1, Some("S"), 0, 0, None, 110, 1, 0),
        ("as_doc", "A.S. DOC", "money", "Columna T Excel (oculta, suma al total)", 200, 0, 1, Some("T"), 0, 0, None, 105, 1, 0),
        ("pac_hosp", "Pac. Hospitalizados", "money", "Columna U Excel", 210, 1, 1, Some("U"), 0, 0, None, 130, 1, 0),
        ("c_espc", "C. ESPC", "money", "Columna V Excel", 220, 1, 1, Some("V"), 0, 0, None, 105, 1, 0),
        ("g_elec", "G. ELEC", "money", "Columna W Excel (oculta, suma al total)", 230, 0, 1, Some("W"), 0, 0, None, 105, 1, 0),
        ("ptes_hosp_x", "Ptes. Hosp (X)", "money", "Columna X Excel (oculta, suma al total)", 240, 0, 1, Some("X"), 0, 0, None, 115, 1, 0),
        ("guayabo", "Guayabo", "money", "Columna Y Excel", 250, 1, 1, Some("Y"), 0, 0, None, 105, 1, 0),
        ("total_calculado", "Total a cobrar", "calculated", "Calculado desde todas las columnas con suma (incluye ocultas). Audita contra Z.", 260, 1, 0, Some("Z"), 0, 0, None, 135, 1, 1),
    ];

    for (key, label, ftype, note, order, vis, sums, excel, req, uniq, cat, width, exp, locked) in
        base_cols
    {
        conn.execute(
            "INSERT OR IGNORE INTO schema_columns (
                key, label, field_type, note, sort_order, visible, sums_to_total,
                excel_col, required, unique_in_month, catalog_key, width, exportable, locked_base
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![key, label, ftype, note, order, vis, sums, excel, req, uniq, cat, width, exp, locked],
        )?;
    }

    for (idx, est) in ESTAMENTOS.iter().enumerate() {
        conn.execute(
            "INSERT OR IGNORE INTO catalogs (id, catalog_key, code, label, sort_order, active)
             VALUES (?1, 'estamentos', ?2, ?3, ?4, 1)",
            params![format!("est-{idx}"), format!("E{}", idx + 1), est, (idx as i64 + 1) * 10],
        )?;
    }

    for (idx, (code, label)) in [
        ("C", "Cuadros"),
        ("T", "Técnicos"),
        ("S", "Servicios"),
        ("O", "Operarios"),
        ("A", "Administrativos"),
    ]
    .iter()
    .enumerate()
    {
        conn.execute(
            "INSERT OR IGNORE INTO catalogs (id, catalog_key, code, label, sort_order, active)
             VALUES (?1, 'categorias', ?2, ?3, ?4, 1)",
            params![format!("cat-{code}"), code, label, (idx as i64 + 1) * 10],
        )?;
    }

    for (idx, (code, label)) in [
        ("PL", "Plantilla"),
        ("PM", "Pluriempleo"),
        ("CD", "Contrato Determinado"),
        ("MI", "Misión"),
    ]
    .iter()
    .enumerate()
    {
        conn.execute(
            "INSERT OR IGNORE INTO catalogs (id, catalog_key, code, label, sort_order, active)
             VALUES (?1, 'vinculos', ?2, ?3, ?4, 1)",
            params![format!("vin-{code}"), code, label, (idx as i64 + 1) * 10],
        )?;
    }

    Ok(())
}

/// Crea un respaldo consistente mediante `VACUUM INTO`, ejecuta `PRAGMA integrity_check`
/// y devuelve su hash SHA-256 verificado. Obligatorio antes de operaciones destructivas.
pub fn create_verified_backup(conn: &Connection, db_path: &Path) -> RhResult<BackupInfo> {
    let backup_dir = default_backup_dir(db_path);
    fs::create_dir_all(&backup_dir)?;
    let ts = Utc::now().format("%Y%m%d_%H%M%S");
    let backup_path = backup_dir.join(format!("rh_salud_backup_{ts}.sqlite"));
    let escaped = backup_path.to_string_lossy().replace('\'', "''");

    conn.execute_batch(&format!("VACUUM INTO '{escaped}';"))?;

    let verify_conn = Connection::open(&backup_path)?;
    let integrity: String = verify_conn.query_row("PRAGMA integrity_check;", [], |r| r.get(0))?;
    if integrity.to_lowercase() != "ok" {
        return Err(RhError::BackupFailed(format!(
            "PRAGMA integrity_check devolvió: {integrity}"
        )));
    }

    let bytes = fs::read(&backup_path)?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let sha256 = hex::encode(hasher.finalize());

    Ok(BackupInfo {
        path: backup_path.to_string_lossy().to_string(),
        sha256,
        bytes: bytes.len() as u64,
        integrity_ok: true,
        created_at: Utc::now().to_rfc3339(),
    })
}
