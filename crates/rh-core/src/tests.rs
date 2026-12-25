use calamine::Data;
use rusqlite::Connection;
use std::collections::BTreeMap;
use std::fs;
use uuid::Uuid;

use crate::audit::audit_month_workers;
use crate::auth::{
    admin_save_user, bootstrap_admin, change_password, list_auth_audit_logs, login_session,
    logout_session, needs_first_run_setup, require_admin, require_can_export,
    reset_password_with_recovery_code, validate_session,
};
use crate::ci::{normalize_grupo, validate_period, Ci11};
use crate::db::{
    create_verified_backup, list_backups, open_database, run_migrations, verify_backup_file,
};
use crate::error::RhError;
use crate::excel::{
    classify_separator, export_workbook_from_db, import_sheets_from_xlsx, parse_sheet_rows,
    preview_xlsx, SeparatorKind,
};
use crate::models::{
    AdminUserSaveInput, ExportScope, ImportSheetMapping, Role, SalaryScale, WorkerQuery,
    WorkerRecord,
};
use crate::money::MoneyCents;
use crate::service::{
    apply_salary_scales_to_open_months, compare_months, compute_dashboard_summary, copy_month,
    create_empty_month, delete_month_with_backup, delete_workers, list_workers_paginated,
    save_salary_scale, save_worker, set_month_closed,
};

fn sample_worker(id: &str, month_id: &str, ci: &str, plaza: &str, vinculo: &str) -> WorkerRecord {
    let mut fields = BTreeMap::new();
    fields.insert("sal_escala".into(), serde_json::json!(450_000));
    fields.insert("sium".into(), serde_json::json!(35_000));
    WorkerRecord {
        id: id.into(),
        month_id: month_id.into(),
        row_order: 1,
        estamento: "Médicos".into(),
        nombre: "Trabajador Prueba Ficticia".into(),
        categoria: "T".into(),
        grupo: "XV".into(),
        ci: ci.into(),
        plaza: plaza.into(),
        cargo: "Médico Especialista I Grado".into(),
        vinculo: vinculo.into(),
        plaza_ocupada: true,
        en_mision: vinculo == "Misión",
        excel_total_cents: Some(MoneyCents(485_000)),
        fields,
        calculated_total_cents: MoneyCents(485_000),
        updated_at: String::new(),
    }
}

#[test]
fn cuban_money_parses_thousands_not_decimal() {
    let m = MoneyCents::parse_cuban("4.500").expect("4.500 debe ser cuatro mil quinientos");
    assert_eq!(m.0, 450_000);
    assert_eq!(m.format_cuban(), "4.500,00");

    let m2 = MoneyCents::parse_cuban("4.500,75").unwrap();
    assert_eq!(m2.0, 450_075);

    let m3 = MoneyCents::parse_cuban("1.250.000").unwrap();
    assert_eq!(m3.0, 125_000_000);

    // Inválidos jamás devuelven cero silencioso
    assert!(MoneyCents::parse_cuban("ABC").is_err());
    assert!(MoneyCents::parse_cuban("").is_err());
    assert!(MoneyCents::parse_cuban("12,345").is_err());
}

#[test]
fn ci11_preserves_leading_zeros_and_normalizes_excel_numeric() {
    let ci = Ci11::parse("00120545678").unwrap();
    assert_eq!(ci.as_str(), "00120545678");

    let from_excel = Ci11::from_excel_numeric(1205456789.0).unwrap();
    assert_eq!(from_excel.as_str(), "01205456789");

    assert!(Ci11::parse("12345").is_err());
    assert!(Ci11::parse("8501011234A").is_err());
}

#[test]
fn group_normalizer_flags_x1_and_x() {
    let (norm, warn) = normalize_grupo("X1");
    assert_eq!(norm, "XI");
    assert!(warn.is_some());

    let (norm2, warn2) = normalize_grupo("x");
    assert_eq!(norm2, "XI");
    assert!(warn2.is_some());

    let (ok, none) = normalize_grupo("XV");
    assert_eq!(ok, "XV");
    assert!(none.is_none());
}

#[test]
fn separator_rows_never_become_workers() {
    let sep = classify_separator("MEDICOS (42)", "", "", "", "");
    assert_eq!(sep, Some(SeparatorKind::Estamento("Médicos".to_string())));

    let sub = classify_separator("PLURIEMPLEO", "", "", "", "");
    assert_eq!(sub, Some(SeparatorKind::Vinculo("Pluriempleo".to_string())));

    let lead = classify_separator("12\u{00a0}Médicos", "", "", "", "");
    assert_eq!(lead, Some(SeparatorKind::Estamento("Médicos".to_string())));

    let cd = classify_separator("3 Contrato  Determinado", "", "", "", "");
    let expected_cd = SeparatorKind::Vinculo("Contrato Determinado".to_string());
    assert_eq!(cd, Some(expected_cd));

    let total = classify_separator("TOTAL MÉDICOS", "", "", "", "");
    assert_eq!(total, Some(SeparatorKind::Ignore));

    let rows = vec![
        vec![Data::String("TITULO".into())],
        vec![Data::String("ENCABEZADO".into())],
        vec![Data::String("MÉDICOS (1)".into())],
        vec![
            Data::String("Ana Pérez Ficticia".into()),
            Data::String("T".into()),
            Data::String("X1".into()),
            Data::Float(90010112345.0),
            Data::String("Médico Especialista".into()),
            Data::Int(5000), // F: Sal Escala
            Data::Int(8),    // G: Antig. años (oculta, no suma)
            Data::Int(400),  // H: Antigüedad
            Data::Empty,
            Data::Empty,
            Data::Empty,
            Data::Empty,
            Data::Empty,
            Data::Empty,
            Data::Int(100), // O: SIUM (oculta, SÍ suma)
            Data::Empty,
            Data::Empty,
            Data::Empty,
            Data::Empty,
            Data::Empty,
            Data::Empty,
            Data::Empty,
            Data::Empty,
            Data::Empty,
            Data::Empty,
            Data::Int(5000), // Z: total Excel intencionalmente descuadrado (calculado = 5500)
        ],
    ];

    let parsed = parse_sheet_rows("m-test", &rows);
    assert_eq!(parsed.separators_skipped, 1);
    assert_eq!(parsed.workers.len(), 1);
    assert_eq!(parsed.workers[0].estamento, "Médicos");
    assert_eq!(parsed.workers[0].calculated_total_cents.0, 550_000);
    assert!(parsed
        .audit_items
        .iter()
        .any(|a| a.kind == "total_mismatch"));
    assert!(parsed
        .audit_items
        .iter()
        .any(|a| a.kind == "group_normalized"));
}

#[test]
fn auth_bootstrap_session_change_recovery_and_rbac() {
    let conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();

    assert!(needs_first_run_setup(&conn).unwrap());
    let boot = bootstrap_admin(&conn, "admin_test", "Administrador", "ClaveSegura2025").unwrap();
    assert!(!needs_first_run_setup(&conn).unwrap());

    let admin = boot.session.user.clone();
    assert_eq!(admin.role, Role::Admin);
    assert!(!admin.must_change_password);
    assert_eq!(boot.recovery_code.len(), 23);
    assert_eq!(boot.recovery_code.matches('-').count(), 3);
    assert!(require_admin(&admin).is_ok());

    // Segunda llamada a bootstrap queda bloqueada
    let dup_boot = bootstrap_admin(&conn, "otro", "Otro", "ClaveSegura2025");
    assert!(dup_boot.is_err());

    // Dos sesiones activas: cambiar clave debe invalidar la otra sesión y devolver nuevo código
    let s2 = login_session(&conn, "admin_test", "ClaveSegura2025").unwrap();
    assert!(validate_session(&conn, &boot.session.token).is_ok());
    assert!(validate_session(&conn, &s2.token).is_ok());

    let bad_pw = change_password(&conn, &s2.token, "ClaveIncorrecta", "NuevaClave2026!");
    assert!(bad_pw.is_err());
    let changed = change_password(&conn, &s2.token, "ClaveSegura2025", "NuevaClave2026!").unwrap();
    assert!(validate_session(&conn, &s2.token).is_ok());
    assert!(validate_session(&conn, &boot.session.token).is_err());

    // Usar el código regenerado funciona una vez y devuelve uno nuevo
    let rec1 = &changed.new_recovery_code;
    let reset1 =
        reset_password_with_recovery_code(&conn, "admin_test", rec1, "FinalClave2027!").unwrap();
    assert_ne!(reset1.new_recovery_code, changed.new_recovery_code);

    // Reutilizar el código anterior falla (un solo uso)
    let reused = reset_password_with_recovery_code(&conn, "admin_test", rec1, "OtraClave9999");
    assert!(reused.is_err());

    // El nuevo código regenerado sí funciona en el siguiente uso
    let rec2 = &reset1.new_recovery_code;
    reset_password_with_recovery_code(&conn, "admin_test", rec2, "ClaveFinal2028!").unwrap();
    let logged = login_session(&conn, "admin_test", "ClaveFinal2028!").unwrap();

    // Logout invalida el token de inmediato
    logout_session(&conn, &logged.token).unwrap();
    assert!(validate_session(&conn, &logged.token).is_err());

    // Crear usuario deshabilitado impide entrar
    let created_reader = admin_save_user(
        &conn,
        &admin,
        AdminUserSaveInput {
            id: None,
            username: "lector_off".into(),
            display_name: "Lector Inactivo".into(),
            role: Role::Reader,
            can_export: false,
            active: false,
            initial_password: Some("LectorClave2025".into()),
        },
    )
    .unwrap();
    assert!(created_reader.recovery_code.is_some());
    let disabled_login = login_session(&conn, "lector_off", "LectorClave2025");
    assert!(disabled_login.is_err());

    // Auditoría de auth sin secretos en texto plano
    let logs = list_auth_audit_logs(&conn, &admin, 30).unwrap();
    assert!(!logs.is_empty());
    for entry in &logs {
        assert!(!entry.detail.contains("ClaveFinal2028!"));
        assert!(!entry.detail.contains(&reset1.new_recovery_code));
    }

    let mut reader = admin;
    reader.role = Role::Reader;
    reader.can_export = false;
    assert!(require_admin(&reader).is_err());
    assert!(require_can_export(&reader).is_err());
    reader.can_export = true;
    assert!(require_can_export(&reader).is_ok());
}

#[test]
fn pluriempleo_same_ci_distinct_plazas_and_duplicate_rejection() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let admin = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;
    let m = create_empty_month(&conn, &admin, "2025-02", "Febrero 2025").unwrap();

    // Mismo CI en dos plazas distintas (Plantilla + Pluriempleo) debe permitirse
    let w1 = sample_worker("", &m.month_id, "00120545678", "Plantilla", "Plantilla");
    let saved1 = save_worker(&mut conn, &admin, w1).unwrap();
    assert_eq!(saved1.plaza, "Plantilla");

    let w2 = sample_worker("", &m.month_id, "00120545678", "Pluriempleo", "Pluriempleo");
    let saved2 = save_worker(&mut conn, &admin, w2).unwrap();
    assert_eq!(saved2.plaza, "Pluriempleo");

    // Duplicado exacto (mismo CI y misma plaza en el mismo mes) debe rechazarse
    let dup = sample_worker("", &m.month_id, "00120545678", "Pluriempleo", "Pluriempleo");
    let err = save_worker(&mut conn, &admin, dup).unwrap_err();
    assert!(matches!(err, RhError::Conflict(_)));

    // Consulta paginada y totales reales en SQLite
    let page = list_workers_paginated(
        &conn,
        WorkerQuery {
            month_id: m.month_id.clone(),
            search: Some("00120545678".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(page.total_count, 2);
    assert_eq!(page.filtered_count, 2);
    assert_eq!(page.grand_total_cents.0, 970_000);

    // Dashboard calculado en Rust refleja exactamente la BD
    let summary = compute_dashboard_summary(&conn, &m.month_id).unwrap();
    assert_eq!(summary.worker_count, 2);
    let nomina = summary
        .kpis
        .iter()
        .find(|k| k.widget_id == "kpi-nomina")
        .unwrap();
    assert_eq!(nomina.value, 970_000);
    let pluri = summary
        .kpis
        .iter()
        .find(|k| k.widget_id == "kpi-pluri")
        .unwrap();
    assert_eq!(pluri.value, 1);
}

#[test]
fn months_copy_close_scales_and_delete_cascade() {
    let tmp_dir = std::env::temp_dir().join(format!("rh_test_{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let db_path = tmp_dir.join("test.sqlite");
    let mut conn = open_database(&db_path).unwrap();

    let admin = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;

    assert!(validate_period("2025-02").is_ok());
    assert!(validate_period("2025-13").is_err());

    let m1 = create_empty_month(&conn, &admin, "2025-01", "Enero 2025").unwrap();
    let w = sample_worker("", &m1.month_id, "90010112345", "Plantilla", "Plantilla");
    let saved_w = save_worker(&mut conn, &admin, w).unwrap();

    let m2 = copy_month(&mut conn, &admin, &m1.month_id, "2025-02", "Febrero 2025").unwrap();
    assert_ne!(m1.month_id, m2.month_id);

    // Cerrar enero protege ediciones, deletes y recálculo de escalas
    set_month_closed(&conn, &admin, &m1.month_id, true).unwrap();
    let del_closed = delete_workers(&mut conn, &admin, &m1.month_id, &[saved_w.id]);
    assert!(del_closed.is_err());

    save_salary_scale(
        &conn,
        &admin,
        SalaryScale {
            grupo: "XV".into(),
            salario_escala_cents: MoneyCents(580_000),
            description: "Actualizado".into(),
            sort_order: 80,
            effective_from: Some("2025-02".into()),
        },
    )
    .unwrap();
    let updated = apply_salary_scales_to_open_months(&mut conn, &admin).unwrap();
    // Solo m2 (abierto y >= 2025-02) debe recalcularse
    assert_eq!(updated, 1);

    // Eliminar m2 crea respaldo verificado y limpia trabajadores sin huérfanos
    let backup = delete_month_with_backup(&mut conn, &db_path, &admin, &m2.month_id, None).unwrap();
    assert!(backup.integrity_ok);
    let remaining_m2: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM workers WHERE month_id = ?1",
            [&m2.month_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(remaining_m2, 0);

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn verified_backup_blocks_tampered_copy_and_excel_roundtrip_works() {
    let tmp_dir = std::env::temp_dir().join(format!("rh_x_{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let db_path = tmp_dir.join("test.sqlite");
    let mut conn = open_database(&db_path).unwrap();
    let admin = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;

    let m = create_empty_month(&conn, &admin, "2025-02", "Febrero 2025").unwrap();
    let w1 = sample_worker("", &m.month_id, "00120545678", "Plantilla", "Plantilla");
    let w2 = sample_worker("", &m.month_id, "00120545678", "Pluriempleo", "Pluriempleo");
    save_worker(&mut conn, &admin, w1).unwrap();
    save_worker(&mut conn, &admin, w2).unwrap();

    // Respaldo verificado real
    let bkp = create_verified_backup(&conn, &db_path).unwrap();
    assert!(bkp.integrity_ok);
    assert!(!list_backups(&conn).unwrap().is_empty());

    // Archivo vacío o corrupto debe fallar verificación de respaldo
    let bad_file = tmp_dir.join("corrupt.sqlite");
    fs::write(&bad_file, b"not a sqlite file").unwrap();
    assert!(matches!(
        verify_backup_file(&conn, &bad_file),
        Err(RhError::BackupFailed(_))
    ));

    // Exportación real .xlsx desde SQLite -> preview_xlsx -> import_sheets_from_xlsx
    let xlsx_path = tmp_dir.join("export_feb.xlsx");
    let exported = export_workbook_from_db(
        &conn,
        &admin,
        &xlsx_path,
        ExportScope::SingleMonth {
            month_id: m.month_id.clone(),
        },
    )
    .unwrap();
    assert_eq!(exported, 2);

    let previews = preview_xlsx(&xlsx_path).unwrap();
    assert_eq!(previews.len(), 1);
    assert_eq!(previews[0].estimated_workers, 2);

    let imported = import_sheets_from_xlsx(
        &mut conn,
        &db_path,
        &admin,
        &xlsx_path,
        vec![ImportSheetMapping {
            sheet_name: previews[0].sheet_name.clone(),
            target_period: "2025-03".into(),
            selected: true,
            replace_existing: false,
            column_overrides: BTreeMap::new(),
        }],
    )
    .unwrap();
    assert_eq!(imported.len(), 1);
    assert_eq!(imported[0].imported_workers, 2);

    let mar_workers = list_workers_paginated(
        &conn,
        WorkerQuery {
            month_id: imported[0].month_id.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(mar_workers.total_count, 2);
    assert!(mar_workers.items.iter().all(|w| w.ci == "00120545678"));

    // Importar sobre un mes cerrado debe bloquearse
    set_month_closed(&conn, &admin, &imported[0].month_id, true).unwrap();
    let closed_err = import_sheets_from_xlsx(
        &mut conn,
        &db_path,
        &admin,
        &xlsx_path,
        vec![ImportSheetMapping {
            sheet_name: previews[0].sheet_name.clone(),
            target_period: "2025-03".into(),
            selected: true,
            replace_existing: true,
            column_overrides: BTreeMap::new(),
        }],
    )
    .unwrap_err();
    assert!(matches!(closed_err, RhError::MonthClosed(_)));

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn audit_and_comparison_respect_pluriempleo_slots() {
    let w1 = sample_worker("1", "m1", "90010112345", "Plantilla", "Plantilla");
    let w_pluri = sample_worker("2", "m1", "90010112345", "Pluriempleo", "Pluriempleo");

    // Pluriempleo con plaza distinta NO debe disparar duplicate_ci
    let audit_ok = audit_month_workers("m1", &[w1.clone(), w_pluri]);
    assert!(!audit_ok.iter().any(|a| a.kind == "duplicate_ci"));

    // Duplicado en la misma plaza SÍ dispara duplicate_ci
    let mut w_dup = sample_worker("3", "m1", "90010112345", "Plantilla", "Plantilla");
    w_dup.calculated_total_cents = MoneyCents(500_000);
    let audit_bad = audit_month_workers("m1", &[w1.clone(), w_dup.clone()]);
    assert!(audit_bad.iter().any(|a| a.kind == "duplicate_ci"));

    let report = compare_months("m1", "m2", &[w1], &[w_dup]);
    assert_eq!(report.movements.len(), 1);
    assert_eq!(report.movements[0].kind, "cambio");
    assert_eq!(report.movements[0].delta_cents.0, 15_000);
}
