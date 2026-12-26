use chrono::Utc;
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

use crate::error::{RhError, RhResult};
use crate::models::{BackupInfo, RestoreBackupResult, ESTAMENTOS};

const CURRENT_SCHEMA_VERSION: i64 = 5;

const CORE_TABLES: &[&str] = &[
    "users",
    "months",
    "workers",
    "schema_columns",
    "catalogs",
    "salary_scales",
    "audit_items",
    "dashboard_widgets",
];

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

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn has_table(conn: &Connection, table: &str) -> RhResult<bool> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        params![table],
        |r| r.get(0),
    )?;
    Ok(count > 0)
}

fn has_column(conn: &Connection, table: &str, column: &str) -> RhResult<bool> {
    if !has_table(conn, table)? {
        return Ok(false);
    }
    let sql = format!("PRAGMA table_info({table})");
    let mut stmt = conn.prepare(&sql)?;
    let cols = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(cols.iter().any(|c| c == column))
}

/// Migraciones aditivas y seguras: nunca borra datos del usuario.
pub fn run_migrations(conn: &Connection) -> RhResult<()> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS schema_migrations (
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

    if current < 2 {
        let needs_plaza = !has_column(conn, "workers", "plaza")?;
        let needs_scale_eff = !has_column(conn, "salary_scales", "effective_from")?;
        let needs_widget_fk = !has_column(conn, "dashboard_widgets", "filter_key")?;
        let needs_widget_fv = !has_column(conn, "dashboard_widgets", "filter_value")?;

        let tx = conn.unchecked_transaction()?;
        if needs_plaza {
            tx.execute(
                "ALTER TABLE workers ADD COLUMN plaza TEXT NOT NULL DEFAULT 'Plantilla'",
                [],
            )?;
            // Si existían registros previos con vínculo Pluriempleo compartiendo CI,
            // se diferencian preservando todos los datos antes del índice compuesto.
            let mut stmt = tx.prepare(
                "SELECT id, month_id, ci, plaza, vinculo, row_order
                 FROM workers ORDER BY month_id, row_order, id",
            )?;
            let existing = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, i64>(5)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            drop(stmt);

            let mut seen = HashSet::new();
            for (id, month_id, ci, plaza, vinculo, row_order) in existing {
                let mut candidate = plaza.trim().to_string();
                if candidate.is_empty() {
                    candidate = "Plantilla".to_string();
                }
                if !seen.insert((month_id.clone(), ci.clone(), candidate.clone())) {
                    let base = if vinculo == "Pluriempleo" {
                        "Pluriempleo"
                    } else {
                        "Plaza"
                    };
                    let mut suffix = row_order.max(2);
                    loop {
                        let next = format!("{base} #{suffix}");
                        if seen.insert((month_id.clone(), ci.clone(), next.clone())) {
                            candidate = next;
                            break;
                        }
                        suffix += 1;
                    }
                    tx.execute(
                        "UPDATE workers SET plaza = ?1 WHERE id = ?2",
                        params![candidate, id],
                    )?;
                }
            }
        }

        if needs_scale_eff {
            tx.execute(
                "ALTER TABLE salary_scales ADD COLUMN effective_from TEXT",
                [],
            )?;
        }
        if needs_widget_fk {
            tx.execute(
                "ALTER TABLE dashboard_widgets ADD COLUMN filter_key TEXT",
                [],
            )?;
        }
        if needs_widget_fv {
            tx.execute(
                "ALTER TABLE dashboard_widgets ADD COLUMN filter_value TEXT",
                [],
            )?;
        }

        tx.execute_batch(
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_workers_month_ci_plaza
             ON workers(month_id, ci, plaza);

             CREATE INDEX IF NOT EXISTS idx_workers_month_estamento
             ON workers(month_id, estamento);

             CREATE TABLE IF NOT EXISTS sessions (
                 token TEXT PRIMARY KEY,
                 user_id TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 expires_at TEXT NOT NULL,
                 revoked_at TEXT,
                 FOREIGN KEY(user_id) REFERENCES users(id) ON DELETE CASCADE
             );

             CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_id);

             CREATE TABLE IF NOT EXISTS auth_audit_logs (
                 id TEXT PRIMARY KEY,
                 event_type TEXT NOT NULL,
                 username TEXT NOT NULL,
                 user_id TEXT,
                 success INTEGER NOT NULL,
                 detail TEXT NOT NULL DEFAULT '',
                 created_at TEXT NOT NULL
             );

             CREATE INDEX IF NOT EXISTS idx_auth_audit_created
             ON auth_audit_logs(created_at DESC);

             CREATE TABLE IF NOT EXISTS backups_log (
                 id TEXT PRIMARY KEY,
                 path TEXT NOT NULL,
                 sha256 TEXT NOT NULL,
                 bytes INTEGER NOT NULL,
                 integrity_ok INTEGER NOT NULL,
                 verified_tables TEXT NOT NULL DEFAULT '',
                 created_at TEXT NOT NULL
             );",
        )?;

        tx.execute(
            "UPDATE schema_columns
             SET unique_in_month = 0,
                 note = 'Carnet de identidad (11 dígitos; combinable con plaza para pluriempleo)'
             WHERE key = 'ci'",
            [],
        )?;

        seed_v2_metadata(&tx)?;

        let description = "Sesiones, auth audit, pluriempleo (month_id, ci, plaza) y backups v2";
        let applied_at = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
            params![2_i64, description, applied_at],
        )?;
        tx.commit()?;
    }

    if current < 3 {
        let has_plain_token = has_column(conn, "sessions", "token")?;
        let has_token_hash = has_column(conn, "sessions", "token_hash")?;
        let has_revoked_at = has_column(conn, "sessions", "revoked_at")?;
        let tx = conn.unchecked_transaction()?;

        if has_plain_token && !has_token_hash {
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS sessions_v3 (
                    token_hash TEXT PRIMARY KEY,
                    user_id TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    expires_at TEXT NOT NULL,
                    revoked_at TEXT,
                    FOREIGN KEY(user_id) REFERENCES users(id) ON DELETE CASCADE
                 );",
            )?;
            let select_sql = if has_revoked_at {
                "SELECT token, user_id, created_at, expires_at, revoked_at FROM sessions"
            } else {
                "SELECT token, user_id, created_at, expires_at, NULL FROM sessions"
            };
            let mut stmt = tx.prepare(select_sql)?;
            let existing = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<String>>(4)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            drop(stmt);

            for (token, user_id, created_at, expires_at, revoked_at) in existing {
                let token_hash = sha256_hex(token.as_bytes());
                tx.execute(
                    "INSERT OR IGNORE INTO sessions_v3 (
                        token_hash, user_id, created_at, expires_at, revoked_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![token_hash, user_id, created_at, expires_at, revoked_at],
                )?;
            }

            tx.execute_batch(
                "DROP TABLE sessions;
                 ALTER TABLE sessions_v3 RENAME TO sessions;
                 CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_id);",
            )?;
        } else if !has_token_hash {
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS sessions (
                    token_hash TEXT PRIMARY KEY,
                    user_id TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    expires_at TEXT NOT NULL,
                    revoked_at TEXT,
                    FOREIGN KEY(user_id) REFERENCES users(id) ON DELETE CASCADE
                 );
                 CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_id);",
            )?;
        }

        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS auth_rate_limits (
                rate_key TEXT PRIMARY KEY,
                failed_attempts INTEGER NOT NULL DEFAULT 0,
                locked_until TEXT,
                last_failed_at TEXT NOT NULL
             );",
        )?;

        let description = "Sesiones con hash SHA-256 y control de intentos fallidos v3";
        let applied_at = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
            params![3_i64, description, applied_at],
        )?;
        tx.commit()?;
    }

    if current < 4 {
        let has_workers = has_table(conn, "workers")?;
        let has_users = has_table(conn, "users")?;
        let has_schema_cols = has_table(conn, "schema_columns")?;
        let has_catalogs = has_table(conn, "catalogs")?;
        let has_widgets = has_table(conn, "dashboard_widgets")?;

        let add_card_id = has_workers && !has_column(conn, "workers", "id_tarjeta")?;
        let add_es_cuadro = has_workers && !has_column(conn, "workers", "es_cuadro")?;
        let add_cert_med = has_workers && !has_column(conn, "workers", "certificado_medico")?;
        let add_lic_mat = has_workers && !has_column(conn, "workers", "licencia_maternidad")?;
        let add_avatar = has_users && !has_column(conn, "users", "avatar_data")?;

        let tx = conn.unchecked_transaction()?;

        if add_card_id {
            tx.execute("ALTER TABLE workers ADD COLUMN id_tarjeta INTEGER", [])?;
        }
        if add_es_cuadro {
            tx.execute(
                "ALTER TABLE workers ADD COLUMN es_cuadro INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if add_cert_med {
            tx.execute(
                "ALTER TABLE workers ADD COLUMN certificado_medico INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if add_lic_mat {
            tx.execute(
                "ALTER TABLE workers ADD COLUMN licencia_maternidad INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if add_avatar {
            tx.execute("ALTER TABLE users ADD COLUMN avatar_data TEXT", [])?;
        }

        if has_workers {
            tx.execute(
                "UPDATE workers
                 SET es_cuadro = 1, estamento = 'Sin clasificar'
                 WHERE lower(trim(estamento)) = 'cuadros'",
                [],
            )?;
            tx.execute_batch(
                "DROP INDEX IF EXISTS idx_workers_month_ci_plaza;
                 CREATE UNIQUE INDEX IF NOT EXISTS idx_workers_month_ci_plaza
                 ON workers(month_id, ci, plaza) WHERE trim(ci) <> '';
                 CREATE INDEX IF NOT EXISTS idx_workers_card_id
                 ON workers(id_tarjeta);",
            )?;
        }

        if has_catalogs {
            tx.execute(
                "DELETE FROM catalogs
                 WHERE catalog_key = 'estamentos' AND lower(trim(label)) = 'cuadros'",
                [],
            )?;
            if has_table(&tx, "salary_scales")? {
                let mut g_stmt = tx.prepare(
                    "SELECT grupo, sort_order FROM salary_scales ORDER BY sort_order ASC",
                )?;
                let g_rows = g_stmt
                    .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
                    .collect::<Result<Vec<_>, _>>()?;
                drop(g_stmt);
                for (grp, ord) in g_rows {
                    let gid = format!("grp-{grp}");
                    tx.execute(
                        "INSERT OR IGNORE INTO catalogs (
                            id, catalog_key, code, label, sort_order, active
                         ) VALUES (?1, 'grupos', ?2, ?2, ?3, 1)",
                        params![gid, grp, ord],
                    )?;
                }
            }
        }

        if has_schema_cols {
            tx.execute(
                "UPDATE schema_columns
                 SET label = 'Área'
                 WHERE key = 'estamento' AND label = 'Estamento'",
                [],
            )?;
            tx.execute(
                "UPDATE schema_columns
                 SET required = 0,
                     note = 'Carnet de identidad (11 dígitos en ocupadas; vacío válido en vacantes)'
                 WHERE key = 'ci'",
                [],
            )?;
            seed_v4_schema_columns(&tx)?;
        }

        if has_widgets {
            tx.execute(
                "UPDATE dashboard_widgets
                 SET title = 'Nómina por área'
                 WHERE id = 'chart-est' AND title = 'Nómina por estamento'",
                [],
            )?;
        }

        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS approved_positions (
                id TEXT PRIMARY KEY,
                year INTEGER NOT NULL,
                area_label TEXT NOT NULL,
                cargo_label TEXT NOT NULL DEFAULT '',
                approved_count INTEGER NOT NULL DEFAULT 0,
                note TEXT NOT NULL DEFAULT '',
                updated_at TEXT NOT NULL,
                UNIQUE(year, area_label, cargo_label)
            );",
        )?;

        let description =
            "ID de tarjeta anual, vacantes sin colisión, Cuadro booleano, plazas aprobadas y avatares v4";
        let applied_at = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
            params![4_i64, description, applied_at],
        )?;
        tx.commit()?;
    }

    if current < 5 {
        let has_workers = has_table(conn, "workers")?;
        let has_schema_cols = has_table(conn, "schema_columns")?;
        let tx = conn.unchecked_transaction()?;

        if has_workers {
            let mut seen_cards: HashSet<(String, i64)> = HashSet::new();
            let mut card_stmt = tx.prepare(
                "SELECT id, month_id, id_tarjeta
                 FROM workers
                 WHERE id_tarjeta IS NOT NULL
                 ORDER BY month_id ASC, row_order ASC, id ASC",
            )?;
            let card_rows = card_stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            drop(card_stmt);

            for (wid, mid, cid) in card_rows {
                if !seen_cards.insert((mid, cid)) {
                    tx.execute(
                        "UPDATE workers SET id_tarjeta = NULL WHERE id = ?1",
                        params![wid],
                    )?;
                }
            }

            tx.execute_batch(
                "CREATE UNIQUE INDEX IF NOT EXISTS idx_workers_month_card_id
                 ON workers(month_id, id_tarjeta) WHERE id_tarjeta IS NOT NULL;",
            )?;
        }

        if has_schema_cols {
            tx.execute(
                "UPDATE schema_columns
                 SET locked_base = 1
                 WHERE excel_col IS NOT NULL AND length(trim(excel_col)) = 1",
                [],
            )?;
        }

        let description = "Blindaje columnas base A-Z y unicidad mensual de ID de tarjeta v5";
        let applied_at = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
            params![5_i64, description, applied_at],
        )?;
        tx.commit()?;
    }

    Ok(())
}

fn seed_v4_schema_columns(conn: &Connection) -> RhResult<()> {
    let v4_cols = [
        BaseColumnSeed {
            key: "id_tarjeta",
            label: "ID Tarjeta",
            field_type: "integer",
            note: "Consecutivo numérico anual de tarjeta RRHH",
            sort_order: 5,
            visible: 1,
            sums_to_total: 0,
            excel_col: None,
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 95,
            exportable: 1,
            locked_base: 1,
        },
        BaseColumnSeed {
            key: "es_cuadro",
            label: "Cuadro",
            field_type: "boolean",
            note: "Marcador Sí/No de dirigente o cuadro",
            sort_order: 56,
            visible: 0,
            sums_to_total: 0,
            excel_col: None,
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 85,
            exportable: 1,
            locked_base: 1,
        },
        BaseColumnSeed {
            key: "certificado_medico",
            label: "Cert. médico",
            field_type: "boolean",
            note: "Incidencia por certificado médico",
            sort_order: 585,
            visible: 0,
            sums_to_total: 0,
            excel_col: None,
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 105,
            exportable: 1,
            locked_base: 1,
        },
        BaseColumnSeed {
            key: "licencia_maternidad",
            label: "Lic. maternidad",
            field_type: "boolean",
            note: "Incidencia por licencia de maternidad",
            sort_order: 586,
            visible: 0,
            sums_to_total: 0,
            excel_col: None,
            required: 0,
            unique_in_month: 0,
            catalog_key: None,
            width: 115,
            exportable: 1,
            locked_base: 1,
        },
    ];
    for col in v4_cols {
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

fn seed_v2_metadata(conn: &Connection) -> RhResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO schema_columns (
            key, label, field_type, note, sort_order, visible, sums_to_total,
            excel_col, required, unique_in_month, catalog_key, width, exportable, locked_base
        ) VALUES (
            'plaza', 'Plaza', 'text',
            'Identificador de plaza (permite pluriempleo con mismo CI)',
            59, 1, 0, NULL, 1, 0, NULL, 135, 1, 1
        )",
        [],
    )?;

    // Escalas salariales de referencia estructural (grupos romanos editables por Admin;
    // nunca incluye datos personales).
    let scales = [
        ("IV", 245_000, "Servicios básicos", 10),
        ("VI", 281_000, "Operarios generales", 20),
        ("VIII", 311_000, "Operarios calificados", 30),
        ("X", 341_000, "Auxiliares y soporte", 40),
        ("XI", 361_000, "Técnicos nivel medio", 50),
        ("XII", 381_000, "Enfermería técnica / Admin", 60),
        ("XIV", 421_000, "Tecnólogos de la salud", 70),
        ("XV", 441_000, "Lic. Enfermería / Especialistas", 80),
        ("XVII", 481_000, "Médicos / Estomatólogos", 90),
        ("XIX", 531_000, "Especialistas II grado", 100),
        ("XXI", 581_000, "Cuadros de dirección", 110),
        ("XXV", 671_000, "Alta dirección hospitalaria", 120),
    ];
    for (grupo, cents, desc, ord) in scales {
        conn.execute(
            "INSERT OR IGNORE INTO salary_scales (
                grupo, salario_escala_cents, description, sort_order
             ) VALUES (?1, ?2, ?3, ?4)",
            params![grupo, cents, desc, ord],
        )?;
    }

    // Widgets iniciales de dashboard únicamente si la tabla está vacía.
    let w_sql = "SELECT COUNT(*) FROM dashboard_widgets";
    let w_count: i64 = conn.query_row(w_sql, [], |r| r.get(0))?;
    if w_count == 0 {
        let widgets = [
            (
                "kpi-nomina",
                "kpi",
                "Nómina total",
                "Fuente única SQL (incluye ocultas)",
                "sum",
                "total_calculado",
                None::<&str>,
                None::<&str>,
                10_i64,
                None::<&str>,
                None::<&str>,
            ),
            (
                "kpi-plazas",
                "kpi",
                "Trabajadores activos",
                "Registros del periodo",
                "count",
                "ci",
                None,
                None,
                20,
                None,
                None,
            ),
            (
                "kpi-mision",
                "kpi",
                "En misión",
                "Personal en colaboración externa",
                "mision",
                "vinculo",
                None,
                None,
                30,
                Some("vinculo"),
                Some("Misión"),
            ),
            (
                "kpi-pluri",
                "kpi",
                "Pluriempleo",
                "Plazas secundarias activas",
                "pluriempleo",
                "vinculo",
                None,
                None,
                40,
                Some("vinculo"),
                Some("Pluriempleo"),
            ),
            (
                "kpi-vac",
                "kpi",
                "Plazas vacantes",
                "Sin ocupación registrada",
                "vacantes",
                "plazaOcupada",
                None,
                None,
                50,
                None,
                None,
            ),
            (
                "chart-est",
                "chart",
                "Nómina por área",
                "Distribución en CUP calculada",
                "sum",
                "total_calculado",
                Some("estamento"),
                Some("bar"),
                60,
                None,
                None,
            ),
            (
                "chart-vin",
                "chart",
                "Composición por vínculo",
                "Cantidad de plazas",
                "count",
                "ci",
                Some("vinculo"),
                Some("pie"),
                70,
                None,
                None,
            ),
            (
                "chart-grp",
                "chart",
                "Masa salarial por grupo escala",
                "Grupos romanos IV–XXV",
                "sum",
                "total_calculado",
                Some("grupo"),
                Some("line"),
                80,
                None,
                None,
            ),
        ];
        for (id, k, t, sub, m, col, grp, ct, ord, fk, fv) in widgets {
            conn.execute(
                "INSERT INTO dashboard_widgets (
                    id, kind, title, subtitle, metric, column_key,
                    group_by, chart_type, sort_order, filter_key, filter_value
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![id, k, t, sub, m, col, grp, ct, ord, fk, fv],
            )?;
        }
    }

    Ok(())
}

/// Siembra únicamente metadatos estructurales (esquema fijo y catálogos base).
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
            unique_in_month: 0,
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
            label: "Área",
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
            locked_base: 1,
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
        let id = format!("cat-{code}");
        let ord = (idx as i64 + 1) * 10;
        conn.execute(
            "INSERT OR IGNORE INTO catalogs (id, catalog_key, code, label, sort_order, active)
             VALUES (?1, 'categorias', ?2, ?3, ?4, 1)",
            params![id, code, label, ord],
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
        let id = format!("vin-{code}");
        let ord = (idx as i64 + 1) * 10;
        conn.execute(
            "INSERT OR IGNORE INTO catalogs (id, catalog_key, code, label, sort_order, active)
             VALUES (?1, 'vinculos', ?2, ?3, ?4, 1)",
            params![id, code, label, ord],
        )?;
    }

    Ok(())
}

fn verify_backup_schema_and_fks(conn: &Connection) -> RhResult<()> {
    if !has_table(conn, "schema_migrations")? {
        let msg = "Falta la tabla 'schema_migrations' en el respaldo.";
        return Err(RhError::BackupFailed(msg.into()));
    }
    let version: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )
        .map_err(|e| RhError::BackupFailed(format!("No se pudo leer versión de esquema: {e}")))?;
    if !(1..=CURRENT_SCHEMA_VERSION).contains(&version) {
        let msg = format!(
            "Versión de esquema no compatible en respaldo ({version}; permitido 1..={CURRENT_SCHEMA_VERSION})."
        );
        return Err(RhError::BackupFailed(msg));
    }

    let required_columns: &[(&str, &[&str])] = &[
        (
            "workers",
            &[
                "id",
                "month_id",
                "ci",
                "plaza",
                "calculated_total_cents",
                "fields_json",
            ],
        ),
        ("months", &["month_id", "period", "closed"]),
        ("users", &["id", "username", "role"]),
        ("schema_columns", &["key", "field_type"]),
        ("catalogs", &["id", "catalog_key", "label"]),
        ("salary_scales", &["grupo", "salario_escala_cents"]),
        ("audit_items", &["id", "month_id", "status"]),
        ("dashboard_widgets", &["id", "kind", "metric"]),
    ];
    for (table, cols) in required_columns {
        for col in *cols {
            if !has_column(conn, table, col)? {
                let msg = format!(
                    "Falta la columna obligatoria '{col}' en la tabla '{table}' del respaldo."
                );
                return Err(RhError::BackupFailed(msg));
            }
        }
    }

    let mut fk_stmt = conn.prepare("PRAGMA foreign_key_check;")?;
    let fk_broken = fk_stmt.query_map([], |_| Ok(()))?.next().is_some();
    if fk_broken {
        let msg = "El respaldo presenta inconsistencias de claves foráneas (foreign_key_check).";
        return Err(RhError::BackupFailed(msg.into()));
    }
    Ok(())
}

/// Verifica una copia de respaldo comprobando `PRAGMA integrity_check`, existencia de tablas
/// clave, columnas esenciales, claves foráneas, conteos exactos y cálculo SHA-256.
pub fn verify_backup_file(
    source_conn: &Connection,
    backup_path: &Path,
) -> RhResult<(String, u64, String)> {
    if !backup_path.exists() {
        let msg = "El archivo de respaldo no fue creado en disco.";
        return Err(RhError::BackupFailed(msg.into()));
    }
    let verify_conn = Connection::open(backup_path)
        .map_err(|e| RhError::BackupFailed(format!("No se pudo abrir el respaldo: {e}")))?;
    let integrity: String = verify_conn
        .query_row("PRAGMA integrity_check;", [], |r| r.get(0))
        .map_err(|e| RhError::BackupFailed(format!("PRAGMA integrity_check falló: {e}")))?;
    if integrity.to_lowercase() != "ok" {
        let msg = format!("PRAGMA integrity_check devolvió: {integrity}");
        return Err(RhError::BackupFailed(msg));
    }

    let mut table_counts = Vec::new();
    for table in CORE_TABLES {
        let exists: i64 = verify_conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            params![table],
            |r| r.get(0),
        )?;
        if exists == 0 {
            let msg = format!("Falta la tabla obligatoria '{table}' en el respaldo.");
            return Err(RhError::BackupFailed(msg));
        }

        let src_count: i64 =
            source_conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
        let bak_count: i64 =
            verify_conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
        if src_count != bak_count {
            let msg = format!(
                "Conteo inconsistente en tabla '{table}': origen {src_count}, respaldo {bak_count}."
            );
            return Err(RhError::BackupFailed(msg));
        }
        table_counts.push(format!("{table}:{bak_count}"));
    }
    verify_backup_schema_and_fks(&verify_conn)?;

    let bytes = fs::read(backup_path)?;
    if bytes.is_empty() {
        let msg = "El archivo de respaldo está vacío.";
        return Err(RhError::BackupFailed(msg.into()));
    }
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let sha256 = hex::encode(hasher.finalize());
    let summary = format!("{} tablas ({})", CORE_TABLES.len(), table_counts.join(", "));
    Ok((sha256, bytes.len() as u64, summary))
}

/// Crea un respaldo consistente mediante `VACUUM INTO`, verifica integridad + tablas + conteos
/// y guarda el registro verificado en `backups_log`. Obligatorio antes de operaciones destructivas.
pub fn create_verified_backup(conn: &Connection, db_path: &Path) -> RhResult<BackupInfo> {
    let backup_dir = default_backup_dir(db_path);
    fs::create_dir_all(&backup_dir)?;
    let ts = Utc::now().format("%Y%m%d_%H%M%S_%3f");
    let backup_path = backup_dir.join(format!("rh_salud_backup_{ts}.sqlite"));
    let escaped = backup_path.to_string_lossy().replace('\'', "''");

    conn.execute_batch(&format!("VACUUM INTO '{escaped}';"))?;

    let (sha256, byte_len, verified_tables) = verify_backup_file(conn, &backup_path)?;
    let id = Uuid::new_v4().to_string();
    let created_at = Utc::now().to_rfc3339();
    let path_str = backup_path.to_string_lossy().to_string();

    let sz = byte_len as i64;
    conn.execute(
        "INSERT INTO backups_log (
            id, path, sha256, bytes, integrity_ok, verified_tables, created_at
         ) VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6)",
        params![id, path_str, sha256, sz, verified_tables, created_at],
    )?;

    Ok(BackupInfo {
        id,
        path: path_str,
        sha256,
        bytes: byte_len,
        integrity_ok: true,
        verified_tables,
        created_at,
    })
}

pub fn list_backups(conn: &Connection) -> RhResult<Vec<BackupInfo>> {
    let mut stmt = conn.prepare(
        "SELECT id, path, sha256, bytes, integrity_ok, verified_tables, created_at
         FROM backups_log ORDER BY created_at DESC LIMIT 50",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(BackupInfo {
                id: r.get(0)?,
                path: r.get(1)?,
                sha256: r.get(2)?,
                bytes: r.get::<_, i64>(3)?.max(0) as u64,
                integrity_ok: r.get::<_, i64>(4)? != 0,
                verified_tables: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn validate_standalone_backup(
    backup_path: &Path,
    expected_sha256: Option<&str>,
) -> RhResult<(String, String)> {
    if !backup_path.exists() {
        let msg = "El archivo de respaldo seleccionado no existe.";
        return Err(RhError::BackupFailed(msg.into()));
    }
    let bytes = fs::read(backup_path)?;
    if bytes.is_empty() {
        let msg = "El archivo de respaldo está vacío.";
        return Err(RhError::BackupFailed(msg.into()));
    }
    let actual_sha = sha256_hex(&bytes);
    if let Some(exp) = expected_sha256.map(str::trim).filter(|s| !s.is_empty()) {
        if !actual_sha.eq_ignore_ascii_case(exp) {
            let msg =
                format!("El hash SHA-256 no coincide (esperado: {exp}, obtenido: {actual_sha}).");
            return Err(RhError::BackupFailed(msg));
        }
    }

    let check_conn = Connection::open(backup_path)
        .map_err(|e| RhError::BackupFailed(format!("No se pudo abrir el respaldo: {e}")))?;
    let integrity: String = check_conn
        .query_row("PRAGMA integrity_check;", [], |r| r.get(0))
        .map_err(|e| RhError::BackupFailed(format!("PRAGMA integrity_check falló: {e}")))?;
    if integrity.to_lowercase() != "ok" {
        let msg = format!("PRAGMA integrity_check devolvió: {integrity}");
        return Err(RhError::BackupFailed(msg));
    }

    let mut table_counts = Vec::new();
    for table in CORE_TABLES {
        let exists: i64 = check_conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            params![table],
            |r| r.get(0),
        )?;
        if exists == 0 {
            let msg = format!("Falta la tabla obligatoria '{table}' en el respaldo.");
            return Err(RhError::BackupFailed(msg));
        }
        let count: i64 =
            check_conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
        table_counts.push(format!("{table}:{count}"));
    }
    verify_backup_schema_and_fks(&check_conn)?;

    let summary = format!("{} tablas ({})", CORE_TABLES.len(), table_counts.join(", "));
    Ok((actual_sha, summary))
}

fn sidecar_path(db_path: &Path, suffix: &str) -> PathBuf {
    let mut os = db_path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

fn rollback_db_files(
    db_path: &Path,
    prev_db: &Path,
    prev_wal: &Path,
    prev_shm: &Path,
    wal_path: &Path,
    shm_path: &Path,
) {
    let _ = fs::remove_file(db_path);
    let _ = fs::remove_file(wal_path);
    let _ = fs::remove_file(shm_path);
    if prev_db.exists() {
        let _ = fs::rename(prev_db, db_path);
    }
    if prev_wal.exists() {
        let _ = fs::rename(prev_wal, wal_path);
    }
    if prev_shm.exists() {
        let _ = fs::rename(prev_shm, shm_path);
    }
}

/// Restaura de forma segura un respaldo SQLite verificado:
/// 1) Valida existencia, SHA-256 (si se proporciona o figura en backups_log), integridad y tablas.
/// 2) Crea un respaldo previo verificado de la base activa antes de tocarla.
/// 3) Sustituye el archivo mediante copias temporales y revierte intacto ante cualquier fallo.
/// 4) Reabre, ejecuta migraciones pendientes y revoca todas las sesiones activas.
pub fn restore_verified_backup(
    conn: &mut Connection,
    db_path: &Path,
    backup_path: &Path,
    expected_sha256: Option<&str>,
) -> RhResult<RestoreBackupResult> {
    let backup_str = backup_path.to_string_lossy().to_string();
    let logged_sha: Option<String> = conn
        .query_row(
            "SELECT sha256 FROM backups_log WHERE path = ?1 ORDER BY created_at DESC LIMIT 1",
            params![backup_str],
            |r| r.get(0),
        )
        .ok();
    let effective_sha = expected_sha256
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(logged_sha.as_deref());

    let (restored_sha256, verified_tables) =
        validate_standalone_backup(backup_path, effective_sha)?;

    let safety_backup = create_verified_backup(conn, db_path)?;

    let parent = db_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let stamp = Uuid::new_v4().to_string();
    let tmp_restore = parent.join(format!("rh_restore_{stamp}.tmp"));
    let prev_db = parent.join(format!("rh_prev_{stamp}.sqlite"));
    let prev_wal = parent.join(format!("rh_prev_{stamp}.wal"));
    let prev_shm = parent.join(format!("rh_prev_{stamp}.shm"));
    let wal_path = sidecar_path(db_path, "-wal");
    let shm_path = sidecar_path(db_path, "-shm");

    fs::copy(backup_path, &tmp_restore).map_err(|e| {
        let _ = fs::remove_file(&tmp_restore);
        RhError::BackupFailed(format!("No se pudo preparar copia temporal: {e}"))
    })?;

    if let Err(err) = validate_standalone_backup(&tmp_restore, Some(&restored_sha256)) {
        let _ = fs::remove_file(&tmp_restore);
        return Err(err);
    }

    let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    let old_conn = std::mem::replace(conn, Connection::open_in_memory()?);
    drop(old_conn);

    if db_path.exists() {
        if let Err(e) = fs::rename(db_path, &prev_db) {
            let _ = fs::remove_file(&tmp_restore);
            if let Ok(reopened) = open_database(db_path) {
                *conn = reopened;
            }
            let msg = format!("No se pudo apartar la base activa: {e}");
            return Err(RhError::BackupFailed(msg));
        }
    }
    if wal_path.exists() {
        let _ = fs::rename(&wal_path, &prev_wal);
    }
    if shm_path.exists() {
        let _ = fs::rename(&shm_path, &prev_shm);
    }

    if let Err(e) = fs::rename(&tmp_restore, db_path) {
        let _ = fs::remove_file(&tmp_restore);
        rollback_db_files(
            db_path, &prev_db, &prev_wal, &prev_shm, &wal_path, &shm_path,
        );
        if let Ok(reopened) = open_database(db_path) {
            *conn = reopened;
        }
        let msg = format!("No se pudo activar el archivo restaurado: {e}");
        return Err(RhError::BackupFailed(msg));
    }

    let reopened = match open_database(db_path) {
        Ok(c) => c,
        Err(err) => {
            rollback_db_files(
                db_path, &prev_db, &prev_wal, &prev_shm, &wal_path, &shm_path,
            );
            if let Ok(orig) = open_database(db_path) {
                *conn = orig;
            }
            return Err(RhError::BackupFailed(format!(
                "La base restaurada no pudo abrirse ni migrarse; se revirtió intacta: {err}"
            )));
        }
    };

    *conn = reopened;
    let _ = fs::remove_file(&prev_db);
    let _ = fs::remove_file(&prev_wal);
    let _ = fs::remove_file(&prev_shm);

    let now = Utc::now().to_rfc3339();
    let revoked_sessions = conn.execute(
        "UPDATE sessions SET revoked_at = ?1 WHERE revoked_at IS NULL",
        params![now],
    )?;

    let log_id = Uuid::new_v4().to_string();
    let _ = conn.execute(
        "INSERT OR IGNORE INTO backups_log (
            id, path, sha256, bytes, integrity_ok, verified_tables, created_at
         ) VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6)",
        params![
            log_id,
            safety_backup.path,
            safety_backup.sha256,
            safety_backup.bytes as i64,
            safety_backup.verified_tables,
            now
        ],
    );

    Ok(RestoreBackupResult {
        restored_from_path: backup_str,
        restored_sha256,
        safety_backup,
        verified_tables,
        revoked_sessions,
    })
}
