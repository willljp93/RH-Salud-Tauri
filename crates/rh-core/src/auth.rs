use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use chrono::Utc;
use rand_core::{OsRng, RngCore};
use rusqlite::{params, Connection};
use uuid::Uuid;

use crate::error::{RhError, RhResult};
use crate::models::{Role, UserAccount};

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

pub fn needs_first_run_setup(conn: &Connection) -> RhResult<bool> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
    Ok(count == 0)
}

/// Crea el administrador inicial sobre base vacía. Sin usuario/clave por defecto en código.
pub fn bootstrap_admin(
    conn: &Connection,
    username: &str,
    display_name: &str,
    password: &str,
) -> RhResult<UserAccount> {
    if !needs_first_run_setup(conn)? {
        return Err(RhError::Conflict(
            "La base de datos ya contiene usuarios. No es posible repetir el arranque inicial."
                .into(),
        ));
    }
    if username.trim().len() < 3 {
        return Err(RhError::Validation(
            "El nombre de usuario debe tener al menos 3 caracteres.".into(),
        ));
    }
    if password.len() < 8 {
        let msg = "La contraseña debe tener al menos 8 caracteres.".to_string();
        return Err(RhError::Validation(msg));
    }

    let id = Uuid::new_v4().to_string();
    let hash = hash_secret(password)?;
    let now = Utc::now().to_rfc3339();
    let uname = username.trim().to_lowercase();
    let dname = display_name.trim();
    conn.execute(
        "INSERT INTO users (id, username, display_name, role, password_hash, can_export, must_change_password, active, created_at)
         VALUES (?1, ?2, ?3, 'admin', ?4, 1, 1, 1, ?5)",
        params![id, uname, dname, hash, now],
    )?;

    Ok(UserAccount {
        id,
        username: uname,
        display_name: dname.to_string(),
        role: Role::Admin,
        can_export: true,
        must_change_password: true,
        active: true,
        created_at: now,
    })
}

pub fn login(conn: &Connection, username: &str, password: &str) -> RhResult<UserAccount> {
    let uname = username.trim().to_lowercase();
    let row = conn.query_row(
        "SELECT id, username, display_name, role, password_hash, can_export, must_change_password, active, created_at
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
                },
                r.get::<_, String>(4)?,
            ))
        },
    );

    let (user, hash) = row.map_err(|_| RhError::Auth("Credenciales inválidas.".into()))?;
    if !user.active {
        return Err(RhError::Auth(
            "Esta cuenta se encuentra deshabilitada.".into(),
        ));
    }
    if !verify_secret(password, &hash) {
        return Err(RhError::Auth("Credenciales inválidas.".into()));
    }
    Ok(user)
}

/// Cambia la contraseña en primer uso y entrega un código de recuperación de un solo uso (almacenado hasheado).
pub fn change_password_with_recovery(
    conn: &Connection,
    user_id: &str,
    new_password: &str,
) -> RhResult<String> {
    if new_password.len() < 8 {
        return Err(RhError::Validation(
            "La nueva contraseña debe tener al menos 8 caracteres.".into(),
        ));
    }
    let pw_hash = hash_secret(new_password)?;
    let recovery = generate_recovery_code();
    let rec_hash = hash_secret(&recovery)?;

    let changed = conn.execute(
        "UPDATE users
         SET password_hash = ?1, recovery_code_hash = ?2, must_change_password = 0
         WHERE id = ?3",
        params![pw_hash, rec_hash, user_id],
    )?;
    if changed == 0 {
        return Err(RhError::NotFound("Usuario no encontrado.".into()));
    }
    Ok(recovery)
}

/// Restablece contraseña usando el código de recuperación de un solo uso y lo invalida.
pub fn reset_password_with_recovery_code(
    conn: &Connection,
    username: &str,
    recovery_code: &str,
    new_password: &str,
) -> RhResult<()> {
    if new_password.len() < 8 {
        return Err(RhError::Validation(
            "La nueva contraseña debe tener al menos 8 caracteres.".into(),
        ));
    }
    let uname = username.trim().to_lowercase();
    let (id, rec_hash): (String, Option<String>) = conn
        .query_row(
            "SELECT id, recovery_code_hash FROM users WHERE username = ?1",
            params![uname],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| RhError::Auth("Usuario o código de recuperación inválido.".into()))?;

    let stored = rec_hash.ok_or_else(|| {
        RhError::Auth("No existe un código de recuperación activo para esta cuenta.".into())
    })?;
    if !verify_secret(recovery_code.trim(), &stored) {
        return Err(RhError::Auth("Código de recuperación inválido.".into()));
    }

    let new_hash = hash_secret(new_password)?;
    conn.execute(
        "UPDATE users SET password_hash = ?1, recovery_code_hash = NULL, must_change_password = 0 WHERE id = ?2",
        params![new_hash, id],
    )?;
    Ok(())
}

pub fn require_admin(user: &UserAccount) -> RhResult<()> {
    if user.role != Role::Admin {
        return Err(RhError::PermissionDenied(
            "Esta operación requiere rol de Administrador.".into(),
        ));
    }
    Ok(())
}

pub fn require_can_export(user: &UserAccount) -> RhResult<()> {
    if user.role == Role::Admin || user.can_export {
        Ok(())
    } else {
        Err(RhError::PermissionDenied(
            "Su cuenta de solo lectura no tiene permiso de exportación.".into(),
        ))
    }
}
