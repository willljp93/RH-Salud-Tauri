use calamine::Data;
use rusqlite::Connection;
use std::collections::BTreeMap;
use std::fs;
use uuid::Uuid;

use crate::audit::{audit_month_workers, save_audit_items, update_audit_status};
use crate::auth::{
    admin_reset_user_password, admin_save_user, bootstrap_admin, change_password,
    get_system_ui_settings, list_auth_audit_logs, list_login_profiles, login_session,
    logout_session, needs_first_run_setup, require_admin, require_can_export,
    require_password_changed, reset_password_with_recovery_code, save_system_ui_settings,
    update_own_avatar, validate_session,
};
use crate::ci::{normalize_grupo, validate_period, Ci11};
use crate::db::{
    create_verified_backup, list_backups, open_database, restore_verified_backup, run_migrations,
    sha256_hex, verify_backup_file,
};
use crate::error::RhError;
use crate::excel::{
    analyze_xlsx_with_db, classify_separator, export_workbook_from_db, import_sheets_from_xlsx,
    import_workbook_with_options, parse_sheet_rows, preview_xlsx, SeparatorKind,
};
use crate::models::{
    AdminUserSaveInput, ApprovedPosition, AuditItem, AuditSeverity, AuditStatus, DashboardFilter,
    ExportScope, FieldType, ImportExecutionOptions, ImportSheetMapping, Role, SalaryScale,
    SchemaColumn, SystemUiSettings, WindowStateConfig, WorkerQuery, WorkerRecord, ESTAMENTOS,
};
use crate::money::MoneyCents;
use crate::service::{
    apply_salary_scales_to_open_months, compare_months, compute_dashboard_summary, copy_month,
    create_empty_month, delete_catalog_item, delete_month_with_backup, delete_workers,
    get_approved_positions_overview, get_catalogs, get_window_state, list_workers_paginated,
    resequence_card_ids_for_year, save_approved_position, save_salary_scale, save_schema_column,
    save_worker, save_window_state, set_month_closed,
};

fn sample_worker(id: &str, month_id: &str, ci: &str, plaza: &str, vinculo: &str) -> WorkerRecord {
    let mut fields = BTreeMap::new();
    fields.insert("sal_escala".into(), serde_json::json!(450_000));
    fields.insert("sium".into(), serde_json::json!(35_000));
    WorkerRecord {
        id: id.into(),
        month_id: month_id.into(),
        row_order: 1,
        id_tarjeta: None,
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
        es_cuadro: false,
        certificado_medico: false,
        licencia_maternidad: false,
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
            avatar_data: None,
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
    let summary = compute_dashboard_summary(&conn, &m.month_id, None).unwrap();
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

#[test]
fn excel_full_roundtrip_all_types_and_pluriempleo() {
    let tmp_dir = std::env::temp_dir().join(format!("rh_rt_{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let db_path = tmp_dir.join("rt.sqlite");
    let mut conn = open_database(&db_path).unwrap();
    let admin = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;

    let extra_cols = [
        ("f_txt", "Obs Corta", FieldType::Text, 300),
        ("f_long", "Nota Larga", FieldType::LongText, 310),
        ("f_int", "Horas Extra", FieldType::Integer, 320),
        ("f_dec", "Porciento Ajuste", FieldType::DecimalPercent, 330),
        ("f_date", "Fecha Alta", FieldType::Date, 340),
        ("f_bool", "Guardia Activa", FieldType::Boolean, 350),
        ("f_ci2", "CI Tutor", FieldType::Ci11, 360),
        ("f_mon", "Bono Especial", FieldType::Money, 370),
    ];
    for (k, lbl, ft, ord) in extra_cols {
        let mut col = SchemaColumn {
            key: k.into(),
            label: lbl.into(),
            field_type: ft,
            note: String::new(),
            sort_order: ord,
            visible: true,
            sums_to_total: ft == FieldType::Money,
            excel_col: None,
            required: false,
            unique_in_month: false,
            default_value: None,
            catalog_key: None,
            formula: None,
            format: None,
            width: 120,
            editable_by_role: "admin".into(),
            exportable: true,
            locked_base: false,
        };
        if k == "f_date" {
            col.note = "Fecha ingreso".into();
        }
        save_schema_column(&mut conn, &admin, col).unwrap();
    }

    let m = create_empty_month(&conn, &admin, "2025-04", "Abril 2025").unwrap();
    let mut w1 = sample_worker("", &m.month_id, "00120545678", "Plantilla", "Plantilla");
    w1.nombre = "María Ñúñez García".into();
    w1.fields
        .insert("f_txt".into(), serde_json::json!("Área Clínico-Quirúrgica"));
    w1.fields.insert(
        "f_long".into(),
        serde_json::json!("Con guardia de sábado y domingo"),
    );
    w1.fields.insert("f_int".into(), serde_json::json!(14));
    w1.fields.insert("f_dec".into(), serde_json::json!(12.5));
    w1.fields
        .insert("f_date".into(), serde_json::json!("2024-09-15"));
    w1.fields.insert("f_bool".into(), serde_json::json!(true));
    w1.fields
        .insert("f_ci2".into(), serde_json::json!("01020304056"));
    w1.fields.insert("f_mon".into(), serde_json::json!(25_050));
    save_worker(&mut conn, &admin, w1).unwrap();

    let mut w2 = sample_worker(
        "",
        &m.month_id,
        "00120545678",
        "Pluriempleo Noct.",
        "Pluriempleo",
    );
    w2.nombre = "María Ñúñez García".into();
    w2.plaza_ocupada = false;
    w2.en_mision = true;
    w2.fields.insert("f_bool".into(), serde_json::json!(false));
    save_worker(&mut conn, &admin, w2).unwrap();

    let xlsx_path = tmp_dir.join("abril_full.xlsx");
    export_workbook_from_db(
        &conn,
        &admin,
        &xlsx_path,
        ExportScope::SingleMonth {
            month_id: m.month_id.clone(),
        },
    )
    .unwrap();

    let previews = preview_xlsx(&xlsx_path).unwrap();
    let imported = import_sheets_from_xlsx(
        &mut conn,
        &db_path,
        &admin,
        &xlsx_path,
        vec![ImportSheetMapping {
            sheet_name: previews[0].sheet_name.clone(),
            target_period: "2025-05".into(),
            selected: true,
            replace_existing: false,
            column_overrides: BTreeMap::new(),
        }],
    )
    .unwrap();

    let may = list_workers_paginated(
        &conn,
        WorkerQuery {
            month_id: imported[0].month_id.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(may.total_count, 2);

    let p1 = may.items.iter().find(|w| w.plaza == "Plantilla").unwrap();
    assert_eq!(p1.nombre, "María Ñúñez García");
    assert_eq!(p1.ci, "00120545678");
    assert!(p1.plaza_ocupada);
    assert!(!p1.en_mision);
    assert_eq!(
        p1.fields.get("f_txt").and_then(|v| v.as_str()),
        Some("Área Clínico-Quirúrgica")
    );
    assert_eq!(p1.fields.get("f_int").and_then(|v| v.as_i64()), Some(14));
    assert_eq!(p1.fields.get("f_dec").and_then(|v| v.as_f64()), Some(12.5));
    assert_eq!(
        p1.fields.get("f_date").and_then(|v| v.as_str()),
        Some("2024-09-15")
    );
    assert_eq!(
        p1.fields.get("f_bool").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(
        p1.fields.get("f_ci2").and_then(|v| v.as_str()),
        Some("01020304056")
    );
    assert_eq!(
        p1.fields.get("f_mon").and_then(|v| v.as_i64()),
        Some(25_050)
    );
    assert_eq!(p1.calculated_total_cents.0, 510_050);

    let p2 = may
        .items
        .iter()
        .find(|w| w.plaza == "Pluriempleo Noct.")
        .unwrap();
    assert_eq!(p2.ci, "00120545678");
    assert!(!p2.plaza_ocupada);
    assert!(p2.en_mision);
    assert_eq!(
        p2.fields.get("f_bool").and_then(|v| v.as_bool()),
        Some(false)
    );
    assert!(!p2.fields.contains_key("f_date"));

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn must_change_password_blocks_protected_commands_and_revokes_others() {
    let conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let admin = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;

    let created = admin_save_user(
        &conn,
        &admin,
        AdminUserSaveInput {
            id: None,
            username: "nuevo_adm".into(),
            display_name: "Admin Nuevo".into(),
            role: Role::Admin,
            can_export: true,
            active: true,
            initial_password: None,
            avatar_data: None,
        },
    )
    .unwrap();
    let temp_pwd = created.temporary_password.unwrap();
    let s1 = login_session(&conn, "nuevo_adm", &temp_pwd).unwrap();
    let s2 = login_session(&conn, "nuevo_adm", &temp_pwd).unwrap();
    assert!(s1.user.must_change_password);
    assert!(matches!(
        require_password_changed(&s1.user),
        Err(RhError::MustChangePassword(_))
    ));
    assert!(matches!(
        require_admin(&s1.user),
        Err(RhError::MustChangePassword(_))
    ));

    change_password(&conn, &s1.token, &temp_pwd, "NuevaClave2029!").unwrap();
    let refreshed = validate_session(&conn, &s1.token).unwrap();
    assert!(!refreshed.must_change_password);
    assert!(require_admin(&refreshed).is_ok());
    assert!(validate_session(&conn, &s2.token).is_err());

    // Reset admin vuelve a activar must_change_password
    let reset = admin_reset_user_password(&conn, &admin, &refreshed.id, None).unwrap();
    let temp2 = reset.temporary_password.unwrap();
    let s3 = login_session(&conn, "nuevo_adm", &temp2).unwrap();
    assert!(s3.user.must_change_password);
}

#[test]
fn full_month_subtotals_and_dashboard_filter_consistency() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let admin = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;
    let m = create_empty_month(&conn, &admin, "2025-06", "Junio 2025").unwrap();

    for i in 0..12_usize {
        let ci = format!("900101{:05}", i);
        let mut w = sample_worker("", &m.month_id, &ci, "Plantilla", "Plantilla");
        w.nombre = format!("Persona Ficticia {i}");
        w.grupo = if i < 7 { "XV".into() } else { "XII".into() };
        w.estamento = if i < 7 {
            "Médicos".into()
        } else {
            "Técnicos".into()
        };
        save_worker(&mut conn, &admin, w).unwrap();
    }

    let page = list_workers_paginated(
        &conn,
        WorkerQuery {
            month_id: m.month_id.clone(),
            group_by: Some("grupo".into()),
            page: Some(1),
            page_size: Some(4),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(page.items.len(), 4);
    assert_eq!(page.total_count, 12);
    let xv = page
        .group_summaries
        .iter()
        .find(|g| g.group_key == "XV")
        .unwrap();
    assert_eq!(xv.count, 7);
    assert_eq!(xv.total_cents.0, 7 * 485_000);

    let filter = DashboardFilter {
        grupos: Some(vec!["XV".into()]),
        ..Default::default()
    };
    let dash = compute_dashboard_summary(&conn, &m.month_id, Some(filter)).unwrap();
    assert_eq!(dash.total_worker_count, 12);
    assert_eq!(dash.worker_count, 7);
    let nomina = dash
        .kpis
        .iter()
        .find(|k| k.widget_id == "kpi-nomina")
        .unwrap();
    assert_eq!(nomina.value, 7 * 485_000);
}

#[test]
fn worker_edit_preserves_untouched_fields_and_validates_types() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let admin = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;
    save_schema_column(
        &mut conn,
        &admin,
        SchemaColumn {
            key: "f_fecha_eval".into(),
            label: "Fecha Eval".into(),
            field_type: FieldType::Date,
            note: String::new(),
            sort_order: 350,
            visible: true,
            sums_to_total: false,
            excel_col: None,
            required: false,
            unique_in_month: false,
            default_value: None,
            catalog_key: None,
            formula: None,
            format: None,
            width: 120,
            editable_by_role: "admin".into(),
            exportable: true,
            locked_base: false,
        },
    )
    .unwrap();

    let m = create_empty_month(&conn, &admin, "2025-07", "Julio 2025").unwrap();
    let mut w = sample_worker("", &m.month_id, "88020212345", "Plantilla", "Plantilla");
    w.fields
        .insert("f_fecha_eval".into(), serde_json::json!("2025-01-20"));
    w.fields
        .insert("antig_anios".into(), serde_json::json!("11"));
    let saved = save_worker(&mut conn, &admin, w).unwrap();

    // Editar omitiendo f_fecha_eval y antig_anios debe preservarlos
    let mut edited = saved.clone();
    edited.nombre = "Nombre Actualizado".into();
    edited.fields.remove("f_fecha_eval");
    edited.fields.remove("antig_anios");
    let res = save_worker(&mut conn, &admin, edited).unwrap();
    assert_eq!(
        res.fields.get("f_fecha_eval").and_then(|v| v.as_str()),
        Some("2025-01-20")
    );
    assert_eq!(
        res.fields.get("antig_anios").and_then(|v| v.as_i64()),
        Some(11)
    );

    // Fecha inválida debe rechazarse
    let mut bad = res.clone();
    bad.fields
        .insert("f_fecha_eval".into(), serde_json::json!("32-13-2025"));
    assert!(matches!(
        save_worker(&mut conn, &admin, bad),
        Err(RhError::Validation(_))
    ));
}

#[test]
fn catalog_delete_in_use_conflicts_and_honest_audit_batch() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let admin = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;
    let m = create_empty_month(&conn, &admin, "2025-08", "Agosto 2025").unwrap();
    let w = sample_worker("", &m.month_id, "91010112345", "Plantilla", "Plantilla");
    let saved = save_worker(&mut conn, &admin, w).unwrap();

    let cats = get_catalogs(&conn).unwrap();
    let med_cat = cats
        .iter()
        .find(|c| c.catalog_key == "estamentos" && c.label == "Médicos")
        .unwrap();
    assert!(matches!(
        delete_catalog_item(&conn, &admin, &med_cat.id),
        Err(RhError::Conflict(_))
    ));

    // Auditoría honesta: duplicate_ci no se aplica automáticamente; group_normalized sí
    let a_dup = AuditItem {
        id: "aud-dup".into(),
        month_id: m.month_id.clone(),
        worker_id: Some(saved.id.clone()),
        worker_name: saved.nombre.clone(),
        ci: saved.ci.clone(),
        kind: "duplicate_ci".into(),
        severity: AuditSeverity::Error,
        message: "Duplicado".into(),
        field_key: Some("ci".into()),
        current_value: saved.ci.clone(),
        suggested_value: None,
        status: AuditStatus::Open,
        created_at: String::new(),
    };
    let a_grp = AuditItem {
        id: "aud-grp".into(),
        month_id: m.month_id.clone(),
        worker_id: Some(saved.id.clone()),
        worker_name: saved.nombre.clone(),
        ci: saved.ci.clone(),
        kind: "group_normalized".into(),
        severity: AuditSeverity::Warning,
        message: "X1 -> XI".into(),
        field_key: Some("grupo".into()),
        current_value: "X1".into(),
        suggested_value: Some("XI".into()),
        status: AuditStatus::Open,
        created_at: String::new(),
    };
    let tx = conn.transaction().unwrap();
    save_audit_items(&tx, &[a_dup, a_grp]).unwrap();
    tx.commit().unwrap();

    let batch = update_audit_status(
        &mut conn,
        &admin,
        &["aud-dup".into(), "aud-grp".into()],
        AuditStatus::Applied,
    )
    .unwrap();
    assert_eq!(batch.applied_count, 1);
    assert_eq!(batch.not_applied_count, 1);

    // Reaplicar aud-grp ya aplicado debe negarse
    let batch2 =
        update_audit_status(&mut conn, &admin, &["aud-grp".into()], AuditStatus::Applied).unwrap();
    assert_eq!(batch2.applied_count, 0);
    assert_eq!(batch2.not_applied_count, 1);
}

#[test]
fn backup_restore_roundtrip_and_corrupt_rejection() {
    let tmp_dir = std::env::temp_dir().join(format!("rh_rst_{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let db_path = tmp_dir.join("live.sqlite");
    let mut conn = open_database(&db_path).unwrap();
    let boot = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025").unwrap();
    let admin = boot.session.user;

    let m1 = create_empty_month(&conn, &admin, "2025-01", "Enero 2025").unwrap();
    let w1 = sample_worker("", &m1.month_id, "90010112345", "Plantilla", "Plantilla");
    save_worker(&mut conn, &admin, w1).unwrap();
    let bkp = create_verified_backup(&conn, &db_path).unwrap();

    // Añadir un segundo mes después del respaldo
    create_empty_month(&conn, &admin, "2025-02", "Febrero 2025").unwrap();

    // Respaldo corrupto o hash incorrecto debe fallar sin alterar la base viva
    let corrupt = tmp_dir.join("bad.sqlite");
    fs::write(&corrupt, b"corrupto").unwrap();
    assert!(restore_verified_backup(&mut conn, &db_path, &corrupt, None).is_err());
    assert!(restore_verified_backup(
        &mut conn,
        &db_path,
        std::path::Path::new(&bkp.path),
        Some("0000")
    )
    .is_err());
    let count_before: i64 = conn
        .query_row("SELECT COUNT(*) FROM months", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count_before, 2);

    // Restauración válida revierte al estado del respaldo y revoca sesiones
    let res = restore_verified_backup(
        &mut conn,
        &db_path,
        std::path::Path::new(&bkp.path),
        Some(&bkp.sha256),
    )
    .unwrap();
    assert!(res.revoked_sessions >= 1);
    let count_after: i64 = conn
        .query_row("SELECT COUNT(*) FROM months", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count_after, 1);
    assert!(validate_session(&conn, &boot.session.token).is_err());

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn hashed_session_tokens_and_progressive_rate_limit() {
    let conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let boot = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025").unwrap();
    let stored_hash: String = conn
        .query_row("SELECT token_hash FROM sessions LIMIT 1", [], |r| r.get(0))
        .unwrap();
    assert_ne!(stored_hash, boot.session.token);
    assert_eq!(stored_hash, sha256_hex(boot.session.token.as_bytes()));

    // 5 fallos seguidos activan bloqueo temporal (RATE_LIMITED), nunca permanente
    for _ in 0..5 {
        let _ = login_session(&conn, "root", "ClaveMala!");
    }
    let blocked = login_session(&conn, "root", "ClaveSegura2025").unwrap_err();
    assert!(matches!(blocked, RhError::RateLimited(_)));

    // Expirar bloqueo temporal manualmente y comprobar que la clave correcta vuelve a entrar
    conn.execute(
        "UPDATE auth_rate_limits SET locked_until = '2020-01-01T00:00:00+00:00'",
        [],
    )
    .unwrap();
    assert!(login_session(&conn, "root", "ClaveSegura2025").is_ok());
}

#[test]
fn migration_v2_to_v3_hashes_existing_plaintext_tokens() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE schema_migrations (
             version INTEGER PRIMARY KEY,
             description TEXT NOT NULL DEFAULT '',
             applied_at TEXT NOT NULL
         );
         CREATE TABLE users (
             id TEXT PRIMARY KEY,
             username TEXT NOT NULL UNIQUE,
             display_name TEXT NOT NULL,
             password_hash TEXT NOT NULL,
             recovery_code_hash TEXT,
             role TEXT NOT NULL,
             can_export INTEGER NOT NULL DEFAULT 0,
             must_change_password INTEGER NOT NULL DEFAULT 0,
             active INTEGER NOT NULL DEFAULT 1,
             created_at TEXT NOT NULL
         );
         CREATE TABLE sessions (
             token TEXT PRIMARY KEY,
             user_id TEXT NOT NULL,
             created_at TEXT NOT NULL,
             expires_at TEXT NOT NULL,
             revoked_at TEXT
         );
         INSERT INTO schema_migrations VALUES (1, 'v1', '2025-01-01T00:00:00Z');
         INSERT INTO schema_migrations VALUES (2, 'v2', '2025-01-02T00:00:00Z');
         INSERT INTO users VALUES (
             'u1', 'legacy', 'Legacy', 'h', 'r', 'admin', 1, 0, 1, '2025-01-01T00:00:00Z'
         );
         INSERT INTO sessions VALUES (
             'plain_tok_123', 'u1', '2025-01-01T00:00:00Z', '2099-01-01T00:00:00Z', NULL
         );",
    )
    .unwrap();
    run_migrations(&conn).unwrap();
    let migrated_hash: String = conn
        .query_row("SELECT token_hash FROM sessions LIMIT 1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(migrated_hash, sha256_hex(b"plain_tok_123"));
}

#[test]
fn vacant_plazas_empty_ci_and_missing_ci_audit() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let admin = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;
    let m = create_empty_month(&conn, &admin, "2026-01", "Enero 2026").unwrap();

    // Dos plazas vacantes con CI vacío deben guardarse sin colisión ni error de CI
    let mut v1 = sample_worker("", &m.month_id, "", "Plantilla", "Plantilla");
    v1.nombre = "Vacante".into();
    v1.plaza_ocupada = false;
    let sv1 = save_worker(&mut conn, &admin, v1).unwrap();
    assert!(sv1.ci.is_empty());
    assert!(sv1.id_tarjeta.is_none());

    let mut v2 = sample_worker("", &m.month_id, "", "Plantilla", "Plantilla");
    v2.nombre = "Vacante".into();
    v2.plaza_ocupada = false;
    let sv2 = save_worker(&mut conn, &admin, v2).unwrap();
    assert!(sv2.ci.is_empty());

    // Plaza cubierta sin CI es válida al guardar pero genera hallazgo missing_ci
    let mut sin_ci = sample_worker("", &m.month_id, "", "Plantilla", "Plantilla");
    sin_ci.nombre = "Persona Sin CI".into();
    sin_ci.plaza_ocupada = true;
    let saved_occ = save_worker(&mut conn, &admin, sin_ci).unwrap();

    let audit = audit_month_workers(&m.month_id, &[sv1, sv2, saved_occ]);
    assert_eq!(audit.iter().filter(|a| a.kind == "missing_ci").count(), 1);
    assert!(!audit.iter().any(|a| a.kind == "invalid_ci"));

    let hidden_vac = list_workers_paginated(
        &conn,
        WorkerQuery {
            month_id: m.month_id.clone(),
            include_vacantes: Some(false),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(hidden_vac.filtered_count, 1);

    let with_vac = list_workers_paginated(
        &conn,
        WorkerQuery {
            month_id: m.month_id,
            include_vacantes: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(with_vac.filtered_count, 3);
}

#[test]
fn card_ids_assigned_per_year_preserved_on_copy_and_resequenced() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let admin = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;
    let m1 = create_empty_month(&conn, &admin, "2026-01", "Enero 2026").unwrap();

    let w1 = sample_worker("", &m1.month_id, "88010112345", "Plantilla", "Plantilla");
    let sw1 = save_worker(&mut conn, &admin, w1).unwrap();
    assert_eq!(sw1.id_tarjeta, Some(1));

    let mut w2 = sample_worker("", &m1.month_id, "89020254321", "Plantilla", "Plantilla");
    w2.es_cuadro = true;
    let sw2 = save_worker(&mut conn, &admin, w2).unwrap();
    assert_eq!(sw2.id_tarjeta, Some(2));

    // Colisión manual de ID de tarjeta en el mismo mes debe rechazarse
    let mut dup_cid = sw2.clone();
    dup_cid.id_tarjeta = Some(1);
    assert!(matches!(
        save_worker(&mut conn, &admin, dup_cid),
        Err(RhError::Conflict(_))
    ));

    // Copiar mes en el mismo año conserva los IDs de tarjeta
    let m2 = copy_month(&mut conn, &admin, &m1.month_id, "2026-02", "Febrero 2026").unwrap();
    let feb = list_workers_paginated(
        &conn,
        WorkerQuery {
            month_id: m2.month_id.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    let feb_w1 = feb.items.iter().find(|w| w.ci == "88010112345").unwrap();
    assert_eq!(feb_w1.id_tarjeta, Some(1));

    // Agrupar Cuadros virtualmente como área sin mutar BD
    let cuadro_grouped = list_workers_paginated(
        &conn,
        WorkerQuery {
            month_id: m2.month_id,
            group_by: Some("estamento_con_cuadros".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let cuadros_grp = cuadro_grouped
        .group_summaries
        .iter()
        .find(|g| g.group_key == "Cuadros")
        .unwrap();
    assert_eq!(cuadros_grp.count, 1);

    let reseq = resequence_card_ids_for_year(&mut conn, &admin, 2026).unwrap();
    assert_eq!(reseq, 4);
}

#[test]
fn cuadros_separator_sets_flag_and_analyze_import_options_work() {
    assert!(!ESTAMENTOS.contains(&"Cuadros"));
    assert_eq!(
        classify_separator("CUADROS (4)", "", "", "", ""),
        Some(SeparatorKind::CuadroSection)
    );

    let tmp_dir = std::env::temp_dir().join(format!("rh_imp_{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let db_path = tmp_dir.join("imp.sqlite");
    let mut conn = open_database(&db_path).unwrap();
    let admin = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;

    let mut m_src = create_empty_month(&conn, &admin, "2026-03", "Marzo 2026").unwrap();
    let mut w = sample_worker("", &m_src.month_id, "92030312345", "Plantilla", "Plantilla");
    w.es_cuadro = true;
    w.certificado_medico = true;
    w.licencia_maternidad = false;
    w.cargo = "Jefe de Servicio Prueba".into();
    w.estamento = "Área Experimental".into();
    save_worker(&mut conn, &admin, w).unwrap();

    let xlsx_path = tmp_dir.join("marzo_2026.xlsx");
    export_workbook_from_db(
        &conn,
        &admin,
        &xlsx_path,
        ExportScope::SingleMonth {
            month_id: m_src.month_id.clone(),
        },
    )
    .unwrap();

    // Analizar sobre BD limpia detecta áreas/cargos nuevos y diferencia
    m_src = create_empty_month(&conn, &admin, "2026-04", "Abril 2026").unwrap();
    let analysis = analyze_xlsx_with_db(&conn, &xlsx_path, None).unwrap();
    assert_eq!(analysis.len(), 1);
    assert_eq!(analysis[0].cuadros_count, 1);
    assert!(analysis[0].preview_workers[0].certificado_medico);

    let res = import_workbook_with_options(
        &mut conn,
        &db_path,
        &admin,
        &xlsx_path,
        vec![ImportSheetMapping {
            sheet_name: analysis[0].sheet_name.clone(),
            target_period: "2026-05".into(),
            selected: true,
            replace_existing: true,
            column_overrides: BTreeMap::new(),
        }],
        ImportExecutionOptions {
            import_month: true,
            import_catalogs: true,
            import_scales: false,
            import_schema: false,
            strategy: "replace".into(),
            legacy_cuadro_area: Some("Administrativos".into()),
        },
    )
    .unwrap();
    assert_eq!(res[0].imported_workers, 1);
    assert!(res[0].catalogs_added >= 1);
    let _ = m_src;
    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn approved_positions_crud_and_overview_gap() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let admin = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;
    let m = create_empty_month(&conn, &admin, "2026-02", "Febrero 2026").unwrap();
    let w = sample_worker("", &m.month_id, "85050512345", "Plantilla", "Plantilla");
    save_worker(&mut conn, &admin, w).unwrap();

    save_approved_position(
        &conn,
        &admin,
        ApprovedPosition {
            id: String::new(),
            year: 2026,
            area_label: "Médicos".into(),
            cargo_label: "Médico Especialista I Grado".into(),
            approved_count: 10,
            note: "Plantilla 2026".into(),
            updated_at: String::new(),
        },
    )
    .unwrap();

    let overview = get_approved_positions_overview(&conn, 2026, Some(&m.month_id)).unwrap();
    assert_eq!(overview.total_approved, 10);
    assert_eq!(overview.total_occupied, 1);
    assert_eq!(overview.total_missing, 9);
}

#[test]
fn login_profiles_avatar_and_settings_roundtrip() {
    let conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let boot = bootstrap_admin(&conn, "root", "Directora RH", "ClaveSegura2025").unwrap();

    let profiles = list_login_profiles(&conn).unwrap();
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].display_name, "Directora RH");

    let fake_avatar = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAAB";
    let updated = update_own_avatar(&conn, &boot.session.token, Some(fake_avatar.into())).unwrap();
    assert_eq!(updated.avatar_data.as_deref(), Some(fake_avatar));

    let saved_ui = save_system_ui_settings(
        &conn,
        &updated,
        SystemUiSettings {
            login_picker_enabled: true,
            show_avatars_in_login: true,
            institution_name: "Hospital Provincial Demo".into(),
        },
    )
    .unwrap();
    assert_eq!(saved_ui.institution_name, "Hospital Provincial Demo");
    assert_eq!(
        get_system_ui_settings(&conn).unwrap().institution_name,
        "Hospital Provincial Demo"
    );

    let win_cfg = WindowStateConfig {
        width: 1440,
        height: 900,
        x: Some(40),
        y: Some(25),
        maximized: false,
    };
    save_window_state(&conn, &win_cfg).unwrap();
    let loaded_win = get_window_state(&conn).unwrap().unwrap();
    assert_eq!(loaded_win.width, 1440);
    assert!(!loaded_win.maximized);
}
