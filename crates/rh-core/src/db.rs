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

        let description = "Esquema inicial RH Salud Tauri v1";
        let applied_at = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
            params![1_i64, description, applied_at],
        )?;
        tx.commit()?;
    }

    Ok(())
}

struct BaseColumnSeed<'a> {
    key: &'a str,
    label: &'a str,
    field_type: &'a str,
    note: &'a str,
    sort_order: i64,
    visible: i64,
    sums_to_total: i64,
    excel_col: Option<&'a str>,
    required: i64,
    unique_in_month: i64,
    catalog_key: Option<&'a str>,
    width: i64,
    exportable: i64,
    locked_base: i64,
}

/// Siembra únicamente metadatos estructurales (esquema fijo, catálogos base y escalas vacías/referencia).
/// Nunca siembra trabajadores demo ni usuarios ni contraseñas prellenadas.
fn seed_default_schema_and_catalogs(conn: &Connection) -> RhResult<()> {
    let base_cols = [
        BaseColumnSeed {
            key: "nombre",
            label: "Nombre y apellidos",
            field_type: "text",
            note: "Columna A Excel",
            sort_order: 10,
            visible: 1,
            sums_to_total: 0,
            excel_col: Some("A"),
            required: 1,
            unique_in_month: 0,
            catalog_key: None,
            width: 220,
            exportable: 1,
            locked_base: 1,
        },
        BaseColumnSeed {
            key: "categoria",
            label: "Cat.",
            field_type: "catalog",
            note: "Categoría ocupacional (C,T,S,O,A)",
            sort_order: 20,
            visible: 1,
            sums_to_total: 0,
            excel_col: Some("B"),
            required: 1,
            unique_in_month: 0,
            catalog_key: Some("categorias"),
            width: 72,
            exportable: 1,
            locked_base: 1,
        },
        BaseColumnSeed {
            key: "grupo",
            label: "Grupo",
            field_type: "catalog",
            note: "Grupo escala romana IV–XXV",
            sort_order: 30,
            visible: 1,
            sums_to_total: 0,
            excel_col: Some("C"),
            required: 1,
            unique_in_month: 0,
            catalog_key: Some("grupos"),
            width: 80,
            exportable: 1,
            locked_base: 1,
        },
        BaseColumnSeed {
            key: "ci",
            label: "CI",
            field_type: "ci11",
            note: "Carnet de identidad (11 dígitos)",
            sort_order: 40,
            visible: 1,
            sums_to_total: 0,
            excel_col: Some("D"),
            required: 1,
            unique_in_month: 1,
            catalog_key: None,
            width: 130,
            exportable: 1,
            locked_base: 1,
        },
        BaseColumnSeed {
            key: "cargo",
            label: "Cargo actual",
            field_type: "catalog",
            note: "Columna E Excel",
            sort_order: 50,
            visible: 1,
            sums_to_total: 0,
            excel_col: Some("E"),
            required: 1,
            unique_in_month: 0,
            catalog_key: Some("cargos"),
            width: 200,
            exportable: 1,
            locked_base: 1,
        },
        BaseColumnSeed {
            key: "estamento",
            label: "Estamento",
            field_type: "catalog",
            note: "Definido por separador de sección",
            sort_order: 55,
            visible: 1,
            sums_to_total: 0,
            excel_col: None,
            required: 1,
            unique_in_month: 0,
            catalog_key: Some("estamentos"),
            width: 155,
            exportable: 1,
            locked_base: 1,
        },
        BaseColumnSeed {
            key: "vinculo",
            label: "Vínculo",
            field_type: "catalog",
            note: "Plantilla / Pluriempleo / Contrato Determinado",
            sort_order: 58,
            visible: 1,
            sums_to_total: 0,
            excel_col: None,
            required: 1,
            unique_in_month: 0,
            catalog_key: Some("vinculos"),
            width: 150,
            exportable: 1,
            locked_base: 1,
        },
        BaseColumnSeed {
            key: "sal_escala",
            label: "Sal. Escala",
            field_type: "money",
            note: "Columna F Excel (desde escala salarial)",
            sort_order: 60,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("F"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 120,
            exportable: 1,
            locked_base: 1,
        },
        BaseColumnSeed {
            key: "antig_anios",
            label: "Antig. años",
            field_type: "integer",
            note: "Columna G Excel (oculta por defecto)",
            sort_order: 70,
            visible: 0,
            sums_to_total: 0,
            excel_col: Some("G"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 95,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "antiguedad",
            label: "Antigüedad",
            field_type: "money",
            note: "Columna H Excel",
            sort_order: 80,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("H"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 115,
            exportable: 1,
            locked_base: 1,
        },
        BaseColumnSeed {
            key: "antig_1",
            label: "Antigüedad 1",
            field_type: "money",
            note: "Columna I sin encabezado (renombrable)",
            sort_order: 90,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("I"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 110,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "antig_2",
            label: "Antigüedad 2",
            field_type: "money",
            note: "Columna J sin encabezado (renombrable)",
            sort_order: 100,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("J"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 110,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "antig_3",
            label: "Antigüedad 3",
            field_type: "money",
            note: "Columna K sin encabezado (renombrable)",
            sort_order: 110,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("K"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 110,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "antig_4",
            label: "Antigüedad 4",
            field_type: "money",
            note: "Columna L sin encabezado (renombrable)",
            sort_order: 120,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("L"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 110,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "cond_laborables",
            label: "Cond. Laborables",
            field_type: "money",
            note: "Columna M Excel",
            sort_order: 130,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("M"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 125,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "cond_especiales",
            label: "Cond. Especiales",
            field_type: "money",
            note: "Columna N Excel",
            sort_order: 140,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("N"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 125,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "sium",
            label: "SIUM",
            field_type: "money",
            note: "Columna O Excel (oculta, suma al total)",
            sort_order: 150,
            visible: 0,
            sums_to_total: 1,
            excel_col: Some("O"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 105,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "maestria",
            label: "Maestría",
            field_type: "money",
            note: "Columna P Excel",
            sort_order: 160,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("P"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 105,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "cat_docente",
            label: "Cat. Docente",
            field_type: "money",
            note: "Columna Q Excel",
            sort_order: 170,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("Q"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 110,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "prov_r",
            label: "Provisional R",
            field_type: "money",
            note: "Columna R sin encabezado (renombrable)",
            sort_order: 180,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("R"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 110,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "prov_s",
            label: "Provisional S",
            field_type: "money",
            note: "Columna S sin encabezado (renombrable)",
            sort_order: 190,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("S"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 110,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "as_doc",
            label: "A.S. DOC",
            field_type: "money",
            note: "Columna T Excel (oculta, suma al total)",
            sort_order: 200,
            visible: 0,
            sums_to_total: 1,
            excel_col: Some("T"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 105,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "pac_hosp",
            label: "Pac. Hospitalizados",
            field_type: "money",
            note: "Columna U Excel",
            sort_order: 210,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("U"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 130,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "c_espc",
            label: "C. ESPC",
            field_type: "money",
            note: "Columna V Excel",
            sort_order: 220,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("V"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 105,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "g_elec",
            label: "G. ELEC",
            field_type: "money",
            note: "Columna W Excel (oculta, suma al total)",
            sort_order: 230,
            visible: 0,
            sums_to_total: 1,
            excel_col: Some("W"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 105,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "ptes_hosp_x",
            label: "Ptes. Hosp (X)",
            field_type: "money",
            note: "Columna X Excel (oculta, suma al total)",
            sort_order: 240,
            visible: 0,
            sums_to_total: 1,
            excel_col: Some("X"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 115,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "guayabo",
            label: "Guayabo",
            field_type: "money",
            note: "Columna Y Excel",
            sort_order: 250,
            visible: 1,
            sums_to_total: 1,
            excel_col: Some("Y"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 105,
            exportable: 1,
            locked_base: 0,
        },
        BaseColumnSeed {
            key: "total_calculado",
            label: "Total a cobrar",
            field_type: "calculated",
            note: "Calculado desde todas las columnas con suma (incluye ocultas). Audita contra Z.",
            sort_order: 260,
            visible: 1,
            sums_to_total: 0,
            excel_col: Some("Z"),
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 135,
            exportable: 1,
            locked_base: 1,
        },
    ];

    for col in base_cols {
        conn.execute(
            "INSERT OR IGNORE INTO schema_columns (
                key, label, field_type, note, sort_order, visible, sums_to_total,
                excel_col, required, unique_in_month, catalog_key, width, exportable, locked_base
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                col.key,
                col.label,
                col.field_type,
                col.note,
                col.sort_order,
                col.visible,
                col.sums_to_total,
                col.excel_col,
                col.required,
                col.unique_in_month,
                col.catalog_key,
                col.width,
                col.exportable,
                col.locked_base
            ],
        )?;
    }

    for (idx, est) in ESTAMENTOS.iter().enumerate() {
        let est_id = format!("est-{idx}");
        let est_code = format!("E{}", idx + 1);
        let sort_order = (idx as i64 + 1) * 10;
        conn.execute(
            "INSERT OR IGNORE INTO catalogs (id, catalog_key, code, label, sort_order, active)
             VALUES (?1, 'estamentos', ?2, ?3, ?4, 1)",
            params![est_id, est_code, est, sort_order],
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
        let msg = format!("PRAGMA integrity_check devolvió: {integrity}");
        return Err(RhError::BackupFailed(msg));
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
