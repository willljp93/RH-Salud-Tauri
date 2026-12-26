use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use chrono::{Duration, Utc};
use rand_core::{OsRng, RngCore};
use rusqlite::{params, Connection};
use uuid::Uuid;

use crate::db::sha256_hex;
use crate::error::{RhError, RhResult};
use crate::models::{
    AdminUserSaveInput, AdminUserSaveResult, AuthAuditEntry, BootstrapResult, LoginUserProfile,
    PasswordResetResult, Role, SessionInfo, SystemUiSettings, UserAccount,
};

const MAX_AVATAR_BYTES: usize = 220_000;

fn normalize_avatar_data(raw: Option<String>) -> RhResult<Option<String>> {
    let Some(val) = raw else {
        return Ok(None);
    };
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if !trimmed.starts_with("data:image/") {
        let msg = "El avatar debe enviarse como imagen Data URI válida.";
        return Err(RhError::Validation(msg.into()));
    }
    if trimmed.len() > MAX_AVATAR_BYTES {
        let msg = "La imagen del avatar supera el límite permitido (150 KB aprox.).";
        return Err(RhError::Validation(msg.into()));
    }
    Ok(Some(trimmed.to_string()))
}

const SESSION_TTL_HOURS: i64 = 12;
const RATE_LIMIT_THRESHOLD: i64 = 5;
const MAX_LOCKOUT_SECONDS: i64 = 900;

fn hash_session_token(token: &str) -> String {
    sha256_hex(token.trim().as_bytes())
}

fn lockout_seconds_for_attempts(attempts: i64) -> i64 {
    if attempts < RATE_LIMIT_THRESHOLD {
        return 0;
    }
    let exp = (attempts - RATE_LIMIT_THRESHOLD).min(5) as u32;
    (30_i64 * 2_i64.pow(exp)).min(MAX_LOCKOUT_SECONDS)
}

fn check_rate_limit(conn: &Connection, rate_key: &str) -> RhResult<()> {
    let row: Option<(i64, Option<String>)> = conn
        .query_row(
            "SELECT failed_attempts, locked_until FROM auth_rate_limits WHERE rate_key = ?1",
            params![rate_key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    let Some((attempts, Some(until_str))) = row else {
        return Ok(());
    };
    let Ok(until) = chrono::DateTime::parse_from_rfc3339(&until_str) else {
        return Ok(());
    };
    let now = Utc::now();
    let remaining = (until.with_timezone(&Utc) - now).num_seconds();
    if remaining > 0 {
        let msg = format!(
            "Cuenta bloqueada temporalmente tras {attempts} intentos fallidos. \
             Reintente en {remaining} s."
        );
        return Err(RhError::RateLimited(msg));
    }
    Ok(())
}

fn register_rate_failure(
    conn: &Connection,
    rate_key: &str,
    event_type: &str,
    username: &str,
    user_id: Option<&str>,
) -> RhResult<Option<i64>> {
    let prev: i64 = conn
        .query_row(
            "SELECT failed_attempts FROM auth_rate_limits WHERE rate_key = ?1",
            params![rate_key],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let attempts = prev + 1;
    let lock_secs = lockout_seconds_for_attempts(attempts);
    let now = Utc::now();
    let now_str = now.to_rfc3339();
    let locked_until = if lock_secs > 0 {
        Some((now + Duration::seconds(lock_secs)).to_rfc3339())
    } else {
        None
    };

    conn.execute(
        "INSERT INTO auth_rate_limits (rate_key, failed_attempts, locked_until, last_failed_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(rate_key) DO UPDATE SET
            failed_attempts = excluded.failed_attempts,
            locked_until = excluded.locked_until,
            last_failed_at = excluded.last_failed_at",
        params![rate_key, attempts, locked_until, now_str],
    )?;

    if lock_secs > 0 {
        let detail = format!(
            "Bloqueo temporal aplicado por {lock_secs} s tras {attempts} intentos ({event_type})."
        );
        let _ = record_auth_audit(conn, "rate_limited", username, user_id, false, &detail);
        return Ok(Some(lock_secs));
    }
    Ok(None)
}

fn clear_rate_limit(conn: &Connection, rate_key: &str) {
    let _ = conn.execute(
        "DELETE FROM auth_rate_limits WHERE rate_key = ?1",
        params![rate_key],
    );
}

fn hash_secret(secret: &str) -> RhResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(secret.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| RhError::Auth(format!("No se pudo generar hash Argon2id: {e}")))
}

fn verify_secret(secret: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .ok()
        .and_then(|parsed| {
            Argon2::default()
                .verify_password(secret.as_bytes(), &parsed)
                .ok()
        })
        .is_some()
}

pub fn generate_recovery_code() -> String {
    let mut raw = [0u8; 10];
    OsRng.fill_bytes(&mut raw);
    let encoded = hex::encode_upper(raw);
    format!(
        "{}-{}-{}-{}",
        &encoded[0..5],
        &encoded[5..10],
        &encoded[10..15],
        &encoded[15..20]
    )
}

fn generate_temporary_password() -> String {
    let mut raw = [0u8; 9];
    OsRng.fill_bytes(&mut raw);
    format!("Rh-{}!", hex::encode(raw))
}

fn generate_session_token() -> String {
    let mut raw = [0u8; 32];
    OsRng.fill_bytes(&mut raw);
    hex::encode(raw)
}

pub fn record_auth_audit(
    conn: &Connection,
    event_type: &str,
    username: &str,
    user_id: Option<&str>,
    success: bool,
    detail: &str,
) -> RhResult<()> {
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    let ok = success as i64;
    conn.execute(
        "INSERT INTO auth_audit_logs (
            id, event_type, username, user_id, success, detail, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, event_type, username, user_id, ok, detail, now],
    )?;
    Ok(())
}

pub fn list_auth_audit_logs(
    conn: &Connection,
    actor: &UserAccount,
    limit: usize,
) -> RhResult<Vec<AuthAuditEntry>> {
    require_admin(actor)?;
    let lim = limit.clamp(1, 500) as i64;
    let mut stmt = conn.prepare(
        "SELECT id, event_type, username, user_id, success, detail, created_at
         FROM auth_audit_logs ORDER BY created_at DESC LIMIT ?1",
    )?;
    let rows = stmt
        .query_map(params![lim], |r| {
            Ok(AuthAuditEntry {
                id: r.get(0)?,
                event_type: r.get(1)?,
                username: r.get(2)?,
                user_id: r.get(3)?,
                success: r.get::<_, i64>(4)? != 0,
                detail: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn create_session_for_user(conn: &Connection, user: UserAccount) -> RhResult<SessionInfo> {
    let token = generate_session_token();
    let token_hash = hash_session_token(&token);
    let now = Utc::now();
    let created_at = now.to_rfc3339();
    let expires_at = (now + Duration::hours(SESSION_TTL_HOURS)).to_rfc3339();
    conn.execute(
        "INSERT INTO sessions (token_hash, user_id, created_at, expires_at, revoked_at)
         VALUES (?1, ?2, ?3, ?4, NULL)",
        params![token_hash, user.id, created_at, expires_at],
    )?;
    Ok(SessionInfo {
        user,
        token,
        expires_at,
    })
}

pub fn needs_first_run_setup(conn: &Connection) -> RhResult<bool> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
    Ok(count == 0)
}

/// Crea el administrador inicial sobre base vacía. Sin usuario/clave por defecto en código.
/// Genera un código de recuperación de un solo uso (almacenado solo como hash Argon2id)
/// y abre la sesión inicial autenticada.
pub fn bootstrap_admin(
    conn: &mut Connection,
    username: &str,
    display_name: &str,
    password: &str,
) -> RhResult<BootstrapResult> {
    if !needs_first_run_setup(conn)? {
        let msg =
            "La base de datos ya contiene usuarios. No es posible repetir el arranque inicial.";
        return Err(RhError::Conflict(msg.into()));
    }
    let uname = username.trim().to_lowercase();
    let dname = display_name.trim();
    if uname.len() < 3 {
        let msg = "El nombre de usuario debe tener al menos 3 caracteres.";
        return Err(RhError::Validation(msg.into()));
    }
    if dname.len() < 2 {
        let msg = "El nombre visible debe tener al menos 2 caracteres.";
        return Err(RhError::Validation(msg.into()));
    }
    if password.len() < 8 {
        let msg = "La contraseña debe tener al menos 8 caracteres.";
        return Err(RhError::Validation(msg.into()));
    }

    let id = Uuid::new_v4().to_string();
    let pw_hash = hash_secret(password)?;
    let recovery_code = generate_recovery_code();
    let rec_hash = hash_secret(&recovery_code)?;
    let now = Utc::now().to_rfc3339();

    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO users (
            id, username, display_name, role, password_hash, recovery_code_hash,
            can_export, must_change_password, active, created_at, avatar_data
        ) VALUES (?1, ?2, ?3, 'admin', ?4, ?5, 1, 0, 1, ?6, NULL)",
        params![id, uname, dname, pw_hash, rec_hash, now],
    )?;

    let user = UserAccount {
        id: id.clone(),
        username: uname.clone(),
        display_name: dname.to_string(),
        role: Role::Admin,
        can_export: true,
        must_change_password: false,
        active: true,
        created_at: now,
        avatar_data: None,
    };

    let session = create_session_for_user(&tx, user)?;
    record_auth_audit(
        &tx,
        "bootstrap_admin",
        &uname,
        Some(&id),
        true,
        "Administrador inicial creado con código de recuperación.",
    )?;
    tx.commit()?;

    Ok(BootstrapResult {
        session,
        recovery_code,
    })
}

fn fetch_user_with_hash(conn: &Connection, username: &str) -> RhResult<(UserAccount, String)> {
    let uname = username.trim().to_lowercase();
    conn.query_row(
        "SELECT id, username, display_name, role, password_hash, can_export,
                must_change_password, active, created_at, avatar_data
         FROM users WHERE username = ?1",
        params![uname],
        |r| {
            let role_s: String = r.get(3)?;
            let role = if role_s == "admin" {
                Role::Admin
            } else {
                Role::Reader
            };
            Ok((
                UserAccount {
                    id: r.get(0)?,
                    username: r.get(1)?,
                    display_name: r.get(2)?,
                    role,
                    can_export: r.get::<_, i64>(5)? != 0,
                    must_change_password: r.get::<_, i64>(6)? != 0,
                    active: r.get::<_, i64>(7)? != 0,
                    created_at: r.get(8)?,
                    avatar_data: r.get(9)?,
                },
                r.get::<_, String>(4)?,
            ))
        },
    )
    .map_err(|_| RhError::Auth("Credenciales inválidas.".into()))
}

pub fn login_session(conn: &Connection, username: &str, password: &str) -> RhResult<SessionInfo> {
    let uname = username.trim().to_lowercase();
    let rate_key = format!("login:{uname}");
    if let Err(err) = check_rate_limit(conn, &rate_key) {
        let _ = record_auth_audit(
            conn,
            "login",
            &uname,
            None,
            false,
            "Intento durante bloqueo.",
        );
        return Err(err);
    }

    let (user, hash) = match fetch_user_with_hash(conn, &uname) {
        Ok(res) => res,
        Err(err) => {
            let _ = record_auth_audit(conn, "login", &uname, None, false, "Usuario no encontrado.");
            if let Ok(Some(secs)) = register_rate_failure(conn, &rate_key, "login", &uname, None) {
                let msg = format!("Demasiados intentos fallidos. Reintente en {secs} s.");
                return Err(RhError::RateLimited(msg));
            }
            return Err(err);
        }
    };

    if !user.active {
        let _ = record_auth_audit(
            conn,
            "login",
            &uname,
            Some(&user.id),
            false,
            "Intento de acceso a cuenta deshabilitada.",
        );
        let msg = "Esta cuenta se encuentra deshabilitada.";
        return Err(RhError::Auth(msg.into()));
    }

    if !verify_secret(password, &hash) {
        let _ = record_auth_audit(
            conn,
            "login",
            &uname,
            Some(&user.id),
            false,
            "Contraseña incorrecta.",
        );
        if let Ok(Some(secs)) =
            register_rate_failure(conn, &rate_key, "login", &uname, Some(&user.id))
        {
            let msg = format!("Demasiados intentos fallidos. Reintente en {secs} s.");
            return Err(RhError::RateLimited(msg));
        }
        return Err(RhError::Auth("Credenciales inválidas.".into()));
    }

    clear_rate_limit(conn, &rate_key);
    let session = create_session_for_user(conn, user.clone())?;
    record_auth_audit(
        conn,
        "login",
        &user.username,
        Some(&user.id),
        true,
        "Inicio de sesión exitoso.",
    )?;
    Ok(session)
}

pub fn validate_session(conn: &Connection, token: &str) -> RhResult<UserAccount> {
    let clean_token = token.trim();
    if clean_token.is_empty() {
        return Err(RhError::Auth("Debe iniciar sesión primero.".into()));
    }
    let token_hash = hash_session_token(clean_token);

    let row = conn.query_row(
        "SELECT s.expires_at, s.revoked_at, u.id, u.username, u.display_name, u.role,
                u.can_export, u.must_change_password, u.active, u.created_at, u.avatar_data
         FROM sessions s
         INNER JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = ?1",
        params![token_hash],
        |r| {
            let role_s: String = r.get(5)?;
            let role = if role_s == "admin" {
                Role::Admin
            } else {
                Role::Reader
            };
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                UserAccount {
                    id: r.get(2)?,
                    username: r.get(3)?,
                    display_name: r.get(4)?,
                    role,
                    can_export: r.get::<_, i64>(6)? != 0,
                    must_change_password: r.get::<_, i64>(7)? != 0,
                    active: r.get::<_, i64>(8)? != 0,
                    created_at: r.get(9)?,
                    avatar_data: r.get(10)?,
                },
            ))
        },
    );

    let (expires_at, revoked_at, user) =
        row.map_err(|_| RhError::Auth("Sesión inválida o cerrada. Inicie sesión.".into()))?;

    if revoked_at.is_some() {
        let msg = "La sesión fue cerrada. Inicie sesión nuevamente.";
        return Err(RhError::Auth(msg.into()));
    }

    let now = Utc::now().to_rfc3339();
    if expires_at <= now {
        let _ = conn.execute(
            "UPDATE sessions SET revoked_at = ?1 WHERE token_hash = ?2 AND revoked_at IS NULL",
            params![now, token_hash],
        );
        let msg = "La sesión ha expirado. Inicie sesión nuevamente.";
        return Err(RhError::Auth(msg.into()));
    }

    if !user.active {
        let msg = "Esta cuenta se encuentra deshabilitada.";
        return Err(RhError::Auth(msg.into()));
    }

    Ok(user)
}

pub fn logout_session(conn: &Connection, token: &str) -> RhResult<()> {
    let clean = token.trim();
    if clean.is_empty() {
        return Ok(());
    }
    let token_hash = hash_session_token(clean);
    let meta: Option<(String, String)> = conn
        .query_row(
            "SELECT u.id, u.username
             FROM sessions s
             INNER JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = ?1",
            params![token_hash],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();

    let now = Utc::now().to_rfc3339();
    conn.execute(
        "UPDATE sessions SET revoked_at = ?1 WHERE token_hash = ?2 AND revoked_at IS NULL",
        params![now, token_hash],
    )?;

    if let Some((uid, uname)) = meta {
        record_auth_audit(
            conn,
            "logout",
            &uname,
            Some(&uid),
            true,
            "Sesión cerrada por el usuario.",
        )?;
    }
    Ok(())
}

/// Cambia la contraseña verificando la clave actual, exigiendo política mínima (>= 8 caracteres),
/// invalidando todas las demás sesiones activas del usuario y entregando un nuevo código de
/// recuperación de un solo uso (almacenado solo como hash Argon2id).
pub fn change_password(
    conn: &mut Connection,
    token: &str,
    current_password: &str,
    new_password: &str,
) -> RhResult<PasswordResetResult> {
    let actor = validate_session(conn, token)?;
    if new_password.len() < 8 {
        let msg = "La nueva contraseña debe tener al menos 8 caracteres.";
        return Err(RhError::Validation(msg.into()));
    }
    if new_password == current_password {
        let msg = "La nueva contraseña debe ser distinta de la contraseña actual.";
        return Err(RhError::Validation(msg.into()));
    }

    let (_, current_hash) = fetch_user_with_hash(conn, &actor.username)?;
    if !verify_secret(current_password, &current_hash) {
        let _ = record_auth_audit(
            conn,
            "password_change",
            &actor.username,
            Some(&actor.id),
            false,
            "Contraseña actual incorrecta.",
        );
        let msg = "La contraseña actual es incorrecta.";
        return Err(RhError::Auth(msg.into()));
    }

    let pw_hash = hash_secret(new_password)?;
    let recovery = generate_recovery_code();
    let rec_hash = hash_secret(&recovery)?;
    let now = Utc::now().to_rfc3339();
    let current_hash_tok = hash_session_token(token);

    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE users
         SET password_hash = ?1, recovery_code_hash = ?2, must_change_password = 0
         WHERE id = ?3",
        params![pw_hash, rec_hash, actor.id],
    )?;

    // Invalida otras sesiones activas para proteger la cuenta tras cambio de clave.
    tx.execute(
        "UPDATE sessions
         SET revoked_at = ?1
         WHERE user_id = ?2 AND token_hash != ?3 AND revoked_at IS NULL",
        params![now, actor.id, current_hash_tok],
    )?;

    record_auth_audit(
        &tx,
        "password_change",
        &actor.username,
        Some(&actor.id),
        true,
        "Contraseña actualizada y otras sesiones invalidadas.",
    )?;
    tx.commit()?;

    Ok(PasswordResetResult {
        new_recovery_code: recovery,
    })
}

/// Restablece contraseña usando el código de recuperación de un solo uso, invalida sesiones
/// previas y regenera inmediatamente un nuevo código de recuperación de un solo uso.
pub fn reset_password_with_recovery_code(
    conn: &mut Connection,
    username: &str,
    recovery_code: &str,
    new_password: &str,
) -> RhResult<PasswordResetResult> {
    if new_password.len() < 8 {
        let msg = "La nueva contraseña debe tener al menos 8 caracteres.";
        return Err(RhError::Validation(msg.into()));
    }
    let uname = username.trim().to_lowercase();
    let rate_key = format!("recover:{uname}");
    if let Err(err) = check_rate_limit(conn, &rate_key) {
        let _ = record_auth_audit(
            conn,
            "recovery_used",
            &uname,
            None,
            false,
            "Intento de recuperación durante bloqueo.",
        );
        return Err(err);
    }

    let row = conn
        .query_row(
            "SELECT id, recovery_code_hash, active FROM users WHERE username = ?1",
            params![uname],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, i64>(2)? != 0,
                ))
            },
        )
        .map_err(|_| RhError::Auth("Usuario o código de recuperación inválido.".into()));

    let (id, rec_hash, active) = match row {
        Ok(v) => v,
        Err(err) => {
            let _ = record_auth_audit(
                conn,
                "recovery_used",
                &uname,
                None,
                false,
                "Usuario inválido en recuperación.",
            );
            if let Ok(Some(secs)) = register_rate_failure(conn, &rate_key, "recover", &uname, None)
            {
                let msg = format!("Demasiados intentos de recuperación. Reintente en {secs} s.");
                return Err(RhError::RateLimited(msg));
            }
            return Err(err);
        }
    };

    if !active {
        let _ = record_auth_audit(
            conn,
            "recovery_used",
            &uname,
            Some(&id),
            false,
            "Cuenta deshabilitada intentó recuperación.",
        );
        let msg = "Esta cuenta se encuentra deshabilitada.";
        return Err(RhError::Auth(msg.into()));
    }

    let stored = rec_hash.ok_or_else(|| {
        RhError::Auth("No existe un código de recuperación activo para esta cuenta.".into())
    })?;
    if !verify_secret(recovery_code.trim(), &stored) {
        let _ = record_auth_audit(
            conn,
            "recovery_used",
            &uname,
            Some(&id),
            false,
            "Código de recuperación incorrecto.",
        );
        if let Ok(Some(secs)) = register_rate_failure(conn, &rate_key, "recover", &uname, Some(&id))
        {
            let msg = format!("Demasiados intentos de recuperación. Reintente en {secs} s.");
            return Err(RhError::RateLimited(msg));
        }
        let msg = "Código de recuperación inválido.";
        return Err(RhError::Auth(msg.into()));
    }

    let new_hash = hash_secret(new_password)?;
    let next_recovery = generate_recovery_code();
    let next_rec_hash = hash_secret(&next_recovery)?;
    let now = Utc::now().to_rfc3339();

    let tx = conn.transaction()?;
    clear_rate_limit(&tx, &rate_key);
    tx.execute(
        "UPDATE users
         SET password_hash = ?1, recovery_code_hash = ?2, must_change_password = 0
         WHERE id = ?3",
        params![new_hash, next_rec_hash, id],
    )?;

    tx.execute(
        "UPDATE sessions SET revoked_at = ?1 WHERE user_id = ?2 AND revoked_at IS NULL",
        params![now, id],
    )?;

    record_auth_audit(
        &tx,
        "recovery_used",
        &uname,
        Some(&id),
        true,
        "Recuperación ejecutada; sesiones cerradas y código regenerado.",
    )?;
    tx.commit()?;

    Ok(PasswordResetResult {
        new_recovery_code: next_recovery,
    })
}

pub fn list_users(conn: &Connection, actor: &UserAccount) -> RhResult<Vec<UserAccount>> {
    require_admin(actor)?;
    let mut stmt = conn.prepare(
        "SELECT id, username, display_name, role, can_export,
                must_change_password, active, created_at, avatar_data
         FROM users ORDER BY created_at ASC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let role_s: String = r.get(3)?;
            let role = if role_s == "admin" {
                Role::Admin
            } else {
                Role::Reader
            };
            Ok(UserAccount {
                id: r.get(0)?,
                username: r.get(1)?,
                display_name: r.get(2)?,
                role,
                can_export: r.get::<_, i64>(4)? != 0,
                must_change_password: r.get::<_, i64>(5)? != 0,
                active: r.get::<_, i64>(6)? != 0,
                created_at: r.get(7)?,
                avatar_data: r.get(8)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Proyección segura previa al inicio de sesión (jamás expone hashes ni códigos).
pub fn list_login_profiles(conn: &Connection) -> RhResult<Vec<LoginUserProfile>> {
    let mut stmt = conn.prepare(
        "SELECT id, username, display_name, role, avatar_data
         FROM users
         WHERE active = 1
         ORDER BY CASE WHEN role = 'admin' THEN 0 ELSE 1 END, created_at ASC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let role_s: String = r.get(3)?;
            let role = if role_s == "admin" {
                Role::Admin
            } else {
                Role::Reader
            };
            Ok(LoginUserProfile {
                id: r.get(0)?,
                username: r.get(1)?,
                display_name: r.get(2)?,
                role,
                avatar_data: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn update_own_avatar(
    conn: &Connection,
    token: &str,
    avatar_data: Option<String>,
) -> RhResult<UserAccount> {
    let actor = validate_session(conn, token)?;
    require_password_changed(&actor)?;
    let clean_avatar = normalize_avatar_data(avatar_data)?;
    conn.execute(
        "UPDATE users SET avatar_data = ?1 WHERE id = ?2",
        params![clean_avatar, actor.id],
    )?;
    let mut updated = actor;
    updated.avatar_data = clean_avatar;
    Ok(updated)
}

pub fn get_system_ui_settings(conn: &Connection) -> RhResult<SystemUiSettings> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_state WHERE key = 'system_ui_settings'",
            [],
            |r| r.get(0),
        )
        .ok();
    match raw {
        Some(json) => Ok(serde_json::from_str(&json).unwrap_or_default()),
        None => Ok(SystemUiSettings::default()),
    }
}

pub fn save_system_ui_settings(
    conn: &Connection,
    actor: &UserAccount,
    settings: SystemUiSettings,
) -> RhResult<SystemUiSettings> {
    require_admin(actor)?;
    let clean = SystemUiSettings {
        login_picker_enabled: settings.login_picker_enabled,
        show_avatars_in_login: settings.show_avatars_in_login,
        institution_name: if settings.institution_name.trim().is_empty() {
            "Plantilla Hospitalaria".to_string()
        } else {
            settings.institution_name.trim().to_string()
        },
    };
    let json = serde_json::to_string(&clean)?;
    conn.execute(
        "INSERT INTO app_state (key, value) VALUES ('system_ui_settings', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![json],
    )?;
    Ok(clean)
}

fn active_admin_count(conn: &Connection, exclude_user_id: Option<&str>) -> RhResult<i64> {
    let count: i64 = match exclude_user_id {
        Some(eid) => conn.query_row(
            "SELECT COUNT(*) FROM users WHERE role = 'admin' AND active = 1 AND id != ?1",
            params![eid],
            |r| r.get(0),
        )?,
        None => conn.query_row(
            "SELECT COUNT(*) FROM users WHERE role = 'admin' AND active = 1",
            [],
            |r| r.get(0),
        )?,
    };
    Ok(count)
}

pub fn admin_save_user(
    conn: &mut Connection,
    actor: &UserAccount,
    input: AdminUserSaveInput,
) -> RhResult<AdminUserSaveResult> {
    require_admin(actor)?;
    let uname = input.username.trim().to_lowercase();
    let dname = input.display_name.trim();
    if uname.len() < 3 {
        let msg = "El nombre de usuario debe tener al menos 3 caracteres.";
        return Err(RhError::Validation(msg.into()));
    }
    if dname.len() < 2 {
        let msg = "El nombre visible debe tener al menos 2 caracteres.";
        return Err(RhError::Validation(msg.into()));
    }
    let role_str = match input.role {
        Role::Admin => "admin",
        Role::Reader => "reader",
    };
    let can_export = input.role == Role::Admin || input.can_export;

    if let Some(uid) = input.id.as_deref().filter(|s| !s.trim().is_empty()) {
        let keeps_active_admin = input.role == Role::Admin && input.active;
        if !keeps_active_admin && active_admin_count(conn, Some(uid))? == 0 {
            let msg = "Debe permanecer al menos una cuenta Administrador activa.";
            return Err(RhError::Conflict(msg.into()));
        }

        let can_exp = can_export as i64;
        let act = input.active as i64;
        let has_avatar_field = input.avatar_data.is_some();
        let clean_avatar = if has_avatar_field {
            normalize_avatar_data(input.avatar_data)?
        } else {
            None
        };
        let tx = conn.transaction()?;
        let updated = if has_avatar_field {
            tx.execute(
                "UPDATE users
                 SET username = ?1, display_name = ?2, role = ?3, can_export = ?4,
                     active = ?5, avatar_data = ?6
                 WHERE id = ?7",
                params![uname, dname, role_str, can_exp, act, clean_avatar, uid],
            )
        } else {
            tx.execute(
                "UPDATE users
                 SET username = ?1, display_name = ?2, role = ?3, can_export = ?4, active = ?5
                 WHERE id = ?6",
                params![uname, dname, role_str, can_exp, act, uid],
            )
        }
        .map_err(|e| RhError::Conflict(format!("No se pudo actualizar usuario: {e}")))?;

        if updated == 0 {
            return Err(RhError::NotFound("Usuario no encontrado.".into()));
        }

        if !input.active {
            let now = Utc::now().to_rfc3339();
            tx.execute(
                "UPDATE sessions SET revoked_at = ?1 WHERE user_id = ?2 AND revoked_at IS NULL",
                params![now, uid],
            )?;
        }

        record_auth_audit(
            &tx,
            "admin_user_update",
            &uname,
            Some(uid),
            true,
            &format!(
                "Actualizado por {} (rol: {role_str}, activo: {})",
                actor.username, input.active
            ),
        )?;
        tx.commit()?;

        return Ok(AdminUserSaveResult {
            users: list_users(conn, actor)?,
            recovery_code: None,
            temporary_password: None,
        });
    }

    let temp_password = match input.initial_password.filter(|p| !p.is_empty()) {
        Some(p) => {
            if p.len() < 8 {
                let msg = "La contraseña inicial debe tener al menos 8 caracteres.";
                return Err(RhError::Validation(msg.into()));
            }
            p
        }
        None => generate_temporary_password(),
    };

    let clean_avatar = normalize_avatar_data(input.avatar_data)?;
    let id = Uuid::new_v4().to_string();
    let pw_hash = hash_secret(&temp_password)?;
    let recovery_code = generate_recovery_code();
    let rec_hash = hash_secret(&recovery_code)?;
    let now = Utc::now().to_rfc3339();

    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO users (
            id, username, display_name, role, password_hash, recovery_code_hash,
            can_export, must_change_password, active, created_at, avatar_data
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?9, ?10)",
        params![
            id,
            uname,
            dname,
            role_str,
            pw_hash,
            rec_hash,
            can_export as i64,
            input.active as i64,
            now,
            clean_avatar
        ],
    )
    .map_err(|e| RhError::Conflict(format!("No se pudo crear usuario '{uname}': {e}")))?;

    record_auth_audit(
        &tx,
        "admin_user_create",
        &uname,
        Some(&id),
        true,
        &format!("Cuenta creada por {} (rol: {role_str}).", actor.username),
    )?;
    tx.commit()?;

    Ok(AdminUserSaveResult {
        users: list_users(conn, actor)?,
        recovery_code: Some(recovery_code),
        temporary_password: Some(temp_password),
    })
}

pub fn admin_reset_user_password(
    conn: &mut Connection,
    actor: &UserAccount,
    user_id: &str,
    custom_temp_password: Option<String>,
) -> RhResult<AdminUserSaveResult> {
    require_admin(actor)?;
    let target_username: String = conn
        .query_row(
            "SELECT username FROM users WHERE id = ?1",
            params![user_id],
            |r| r.get(0),
        )
        .map_err(|_| RhError::NotFound("Usuario no encontrado.".into()))?;

    let temp_password = match custom_temp_password.filter(|p| !p.is_empty()) {
        Some(p) => {
            if p.len() < 8 {
                let msg = "La contraseña temporal debe tener al menos 8 caracteres.";
                return Err(RhError::Validation(msg.into()));
            }
            p
        }
        None => generate_temporary_password(),
    };

    let pw_hash = hash_secret(&temp_password)?;
    let recovery_code = generate_recovery_code();
    let rec_hash = hash_secret(&recovery_code)?;
    let now = Utc::now().to_rfc3339();

    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE users
         SET password_hash = ?1, recovery_code_hash = ?2, must_change_password = 1
         WHERE id = ?3",
        params![pw_hash, rec_hash, user_id],
    )?;

    tx.execute(
        "UPDATE sessions SET revoked_at = ?1 WHERE user_id = ?2 AND revoked_at IS NULL",
        params![now, user_id],
    )?;

    record_auth_audit(
        &tx,
        "admin_password_reset",
        &target_username,
        Some(user_id),
        true,
        &format!("Clave restablecida por administrador {}.", actor.username),
    )?;
    tx.commit()?;

    Ok(AdminUserSaveResult {
        users: list_users(conn, actor)?,
        recovery_code: Some(recovery_code),
        temporary_password: Some(temp_password),
    })
}

pub fn admin_delete_user(
    conn: &mut Connection,
    actor: &UserAccount,
    user_id: &str,
) -> RhResult<Vec<UserAccount>> {
    require_admin(actor)?;
    if actor.id == user_id {
        let msg = "No puede eliminar su propia cuenta en sesión.";
        return Err(RhError::Conflict(msg.into()));
    }
    let (uname, role_s): (String, String) = conn
        .query_row(
            "SELECT username, role FROM users WHERE id = ?1",
            params![user_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| RhError::NotFound("Usuario no encontrado.".into()))?;

    if role_s == "admin" && active_admin_count(conn, Some(user_id))? == 0 {
        let msg = "Debe existir al menos una cuenta Administrador activa.";
        return Err(RhError::Conflict(msg.into()));
    }

    let tx = conn.transaction()?;
    tx.execute("DELETE FROM users WHERE id = ?1", params![user_id])?;
    record_auth_audit(
        &tx,
        "admin_user_delete",
        &uname,
        Some(user_id),
        true,
        &format!("Cuenta eliminada por {}.", actor.username),
    )?;
    tx.commit()?;
    list_users(conn, actor)
}

pub fn require_password_changed(user: &UserAccount) -> RhResult<()> {
    if user.must_change_password {
        let msg = "Debe cambiar su contraseña temporal antes de acceder al sistema.";
        return Err(RhError::MustChangePassword(msg.into()));
    }
    Ok(())
}

pub fn require_admin(user: &UserAccount) -> RhResult<()> {
    require_password_changed(user)?;
    if user.role != Role::Admin {
        let msg = "Esta operación requiere rol de Administrador.";
        return Err(RhError::PermissionDenied(msg.into()));
    }
    Ok(())
}

pub fn require_can_export(user: &UserAccount) -> RhResult<()> {
    require_password_changed(user)?;
    if user.role == Role::Admin || user.can_export {
        Ok(())
    } else {
        Err(RhError::PermissionDenied(
            "Su cuenta de solo lectura no tiene permiso de exportación.".into(),
        ))
    }
}
