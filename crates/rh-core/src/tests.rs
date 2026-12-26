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
    AdminUserSaveInput, ApprovedPosition, AuditItem, AuditSeverity, AuditStatus, CatalogItem,
    DashboardFilter, DashboardWidget, ExportScope, FieldType, ImportExecutionOptions,
    ImportSheetMapping, Role, SalaryScale, SchemaColumn, SystemUiSettings, WindowStateConfig,
    WorkerQuery, WorkerRecord, ESTAMENTOS,
};
use crate::money::MoneyCents;
use crate::service::{
    apply_salary_scales_to_open_months, clear_month_with_backup, compare_months,
    compute_dashboard_summary, copy_month, create_empty_month, delete_catalog_item,
    delete_month_with_backup, delete_schema_column, delete_workers,
    get_approved_positions_overview, get_catalogs, get_schema, get_window_state,
    list_workers_paginated, resequence_card_ids_for_year, save_approved_position,
    save_catalog_item, save_dashboard_widgets, save_salary_scale, save_schema_column,
    save_window_state, save_worker, set_month_closed,
};
use rust_xlsxwriter::Workbook;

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
    assert_eq!(norm2, "X");
    assert!(warn2.is_none());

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
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();

    assert!(needs_first_run_setup(&conn).unwrap());
    let boot =
        bootstrap_admin(&mut conn, "admin_test", "Administrador", "ClaveSegura2025").unwrap();
    assert!(!needs_first_run_setup(&conn).unwrap());

    let admin = boot.session.user.clone();
    assert_eq!(admin.role, Role::Admin);
    assert!(!admin.must_change_password);
    assert_eq!(boot.recovery_code.len(), 23);
    assert_eq!(boot.recovery_code.matches('-').count(), 3);
    assert!(require_admin(&admin).is_ok());

    // Segunda llamada a bootstrap queda bloqueada
    let dup_boot = bootstrap_admin(&mut conn, "otro", "Otro", "ClaveSegura2025");
    assert!(dup_boot.is_err());

    // Dos sesiones activas: cambiar clave debe invalidar la otra sesión y devolver nuevo código
    let s2 = login_session(&conn, "admin_test", "ClaveSegura2025").unwrap();
    assert!(validate_session(&conn, &boot.session.token).is_ok());
    assert!(validate_session(&conn, &s2.token).is_ok());

    let bad_pw = change_password(&mut conn, &s2.token, "ClaveIncorrecta", "NuevaClave2026!");
    assert!(bad_pw.is_err());
    let changed =
        change_password(&mut conn, &s2.token, "ClaveSegura2025", "NuevaClave2026!").unwrap();
    assert!(validate_session(&conn, &s2.token).is_ok());
    assert!(validate_session(&conn, &boot.session.token).is_err());

    // Usar el código regenerado funciona una vez y devuelve uno nuevo
    let rec1 = &changed.new_recovery_code;
    let reset1 =
        reset_password_with_recovery_code(&mut conn, "admin_test", rec1, "FinalClave2027!")
            .unwrap();
    assert_ne!(reset1.new_recovery_code, changed.new_recovery_code);

    // Reutilizar el código anterior falla (un solo uso)
    let reused = reset_password_with_recovery_code(&mut conn, "admin_test", rec1, "OtraClave9999");
    assert!(reused.is_err());

    // El nuevo código regenerado sí funciona en el siguiente uso
    let rec2 = &reset1.new_recovery_code;
    reset_password_with_recovery_code(&mut conn, "admin_test", rec2, "ClaveFinal2028!").unwrap();
    let logged = login_session(&conn, "admin_test", "ClaveFinal2028!").unwrap();

    // Logout invalida el token de inmediato
    logout_session(&conn, &logged.token).unwrap();
    assert!(validate_session(&conn, &logged.token).is_err());

    // Crear usuario deshabilitado impide entrar
    let created_reader = admin_save_user(
        &mut conn,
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
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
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

    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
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
    let backup =
        delete_month_with_backup(&mut conn, &db_path, &admin, &m2.month_id, "ELIMINAR MES")
            .unwrap();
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
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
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
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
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
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;

    let created = admin_save_user(
        &mut conn,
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
    let res = require_admin(&s1.user);
    assert!(matches!(res, Err(RhError::MustChangePassword(_))));

    change_password(&mut conn, &s1.token, &temp_pwd, "NuevaClave2029!").unwrap();
    let refreshed = validate_session(&conn, &s1.token).unwrap();
    assert!(!refreshed.must_change_password);
    assert!(require_admin(&refreshed).is_ok());
    assert!(validate_session(&conn, &s2.token).is_err());

    // Reset admin vuelve a activar must_change_password
    let reset = admin_reset_user_password(&mut conn, &admin, &refreshed.id, None).unwrap();
    let temp2 = reset.temporary_password.unwrap();
    let s3 = login_session(&conn, "nuevo_adm", &temp2).unwrap();
    assert!(s3.user.must_change_password);
}

#[test]
fn full_month_subtotals_and_dashboard_filter_consistency() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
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
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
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
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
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
    let boot = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025").unwrap();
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
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let boot = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025").unwrap();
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
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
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
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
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
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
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
    let analysis = analyze_xlsx_with_db(&conn, &xlsx_path, None, None).unwrap();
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
            expected_file_sha256: Some(analysis[0].file_sha256.clone()),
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
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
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
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let boot = bootstrap_admin(&mut conn, "root", "Directora RH", "ClaveSegura2025").unwrap();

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
    let loaded_ui = get_system_ui_settings(&conn).unwrap();
    assert_eq!(loaded_ui.institution_name, "Hospital Provincial Demo");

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

#[test]
fn febrero_a_aa_double_header_hidden_cols_large_sheet_and_sha_check() {
    let tmp_dir = std::env::temp_dir().join(format!("rh_feb_{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let db_path = tmp_dir.join("feb.sqlite");
    let mut conn = open_database(&db_path).unwrap();
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;

    let xlsx_path = tmp_dir.join("febrero_ficticio.xlsx");
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("FEBRERO 2026").unwrap();

    // Encabezado doble estilo FEBRERO A-AA (columnas I-L y R-S sin texto, G/O/T/W/X ocultas)
    ws.write_string(0, 0, "PLANILLA FICTICIA INSTITUCIÓN DEMO")
        .unwrap();
    let hdr_row1 = [
        (0_u16, "Nombre y Apellidos"),
        (1, "Cat."),
        (2, "Grupo"),
        (3, "CI"),
        (4, "Cargo"),
        (5, "Sal. Escala"),
        (7, "Antigüedad"),
        (12, "CLA"),
        (13, "Noct."),
        (15, "Maestría"),
        (16, "Cat. Docente"),
        (20, "Pac. Hosp"),
        (21, "C. Espc"),
        (24, "Guayabo"),
        (25, "Total"),
        (26, "Auxiliar AA"),
        (27, "Bono Guardias"),
    ];
    for (c, lbl) in hdr_row1 {
        ws.write_string(1, c, lbl).unwrap();
    }
    ws.write_string(2, 6, "Años").unwrap();
    ws.write_string(2, 14, "SIUM").unwrap();
    for hidden_col in [6_u16, 14, 19, 22, 23] {
        ws.set_column_hidden(hidden_col).unwrap();
    }

    let mut r = 3_u32;
    ws.write_string(r, 0, "CUADROS (2)").unwrap();
    r += 1;
    for i in 0..2_u32 {
        ws.write_string(r, 0, format!("Dirigente Ficticio {i}"))
            .unwrap();
        ws.write_string(r, 1, "C").unwrap();
        ws.write_string(r, 2, "XIX").unwrap();
        ws.write_string(r, 3, format!("810101000{:02}", i)).unwrap();
        ws.write_string(r, 4, "Director Ficticio").unwrap();
        ws.write_number(r, 5, 5000.0).unwrap();
        ws.write_number(r, 6, 12.0).unwrap(); // G oculta: años, no suma
        ws.write_number(r, 8, 50.0).unwrap(); // I sin texto
        ws.write_number(r, 9, 25.0).unwrap(); // J sin texto
        ws.write_number(r, 10, 15.0).unwrap(); // K sin texto
        ws.write_number(r, 11, 10.0).unwrap(); // L sin texto
        ws.write_number(r, 14, 100.0).unwrap(); // O (SIUM) oculta, suma
        ws.write_number(r, 17, 20.0).unwrap(); // R sin texto
        ws.write_number(r, 18, 30.0).unwrap(); // S sin texto
        ws.write_number(r, 19, 40.0).unwrap(); // T (AS DOC) oculta, suma
        ws.write_number(r, 22, 12.0).unwrap(); // W (G. ELEC) oculta, suma
        ws.write_number(r, 23, 8.0).unwrap(); // X (Ptes. Hosp X) oculta, suma
        ws.write_number(r, 25, 5310.0).unwrap(); // Total exacto
        ws.write_string(r, 26, "No importar AA").unwrap();
        ws.write_number(r, 27, 150.5).unwrap(); // AB extra dinero
        r += 1;
    }

    ws.write_string(r, 0, "MÉDICOS (402)").unwrap();
    r += 1;
    for i in 0..402_u32 {
        ws.write_string(r, 0, format!("Médico Ficticio {i}"))
            .unwrap();
        ws.write_string(r, 1, "T").unwrap();
        ws.write_string(r, 2, "X").unwrap();
        ws.write_string(r, 3, format!("850202{:05}", i)).unwrap();
        ws.write_string(r, 4, "Médico Especialista").unwrap();
        ws.write_number(r, 5, 4500.0).unwrap();
        ws.write_number(r, 25, 4500.0).unwrap();
        ws.write_number(r, 27, 80.0).unwrap();
        r += 1;
    }
    for _ in 0..2_u32 {
        ws.write_string(r, 0, "VACANTE").unwrap();
        ws.write_string(r, 1, "T").unwrap();
        ws.write_string(r, 2, "XV").unwrap();
        ws.write_string(r, 4, "Médico Especialista").unwrap();
        ws.write_number(r, 5, 4500.0).unwrap();
        ws.write_number(r, 25, 4500.0).unwrap();
        r += 1;
    }
    ws.write_string(r, 0, "SUBTOTAL MÉDICOS").unwrap();
    r += 1;
    ws.write_string(r, 0, "TOTAL GENERAL").unwrap();
    wb.save(&xlsx_path).unwrap();

    let mut targets = BTreeMap::new();
    targets.insert("FEBRERO 2026".to_string(), "2026-09".to_string());
    let analysis = analyze_xlsx_with_db(&conn, &xlsx_path, None, Some(&targets)).unwrap();
    assert_eq!(analysis.len(), 1);
    let a = &analysis[0];
    assert_eq!(a.estimated_workers, 406);
    assert_eq!(a.vacant_count, 2);
    assert_eq!(a.cuadros_count, 2);
    assert_eq!(a.legacy_cuadro_rows, 2);
    assert_eq!(a.diff_vs_db.as_ref().unwrap().period, "2026-09");
    assert_eq!(a.preview_workers[0].estamento, "Sin clasificar");
    assert_eq!(a.preview_workers[0].calculated_total_cents.0, 531_000);

    // El análisis debe detectar AB como FieldType::Money
    let ab_col = a
        .detected_columns
        .iter()
        .find(|c| c.letter == "AB")
        .unwrap();
    assert_eq!(ab_col.inferred_type, Some(FieldType::Money));

    // SHA-256 obsoleto se rechaza explícitamente
    let stale_err = import_workbook_with_options(
        &mut conn,
        &db_path,
        &admin,
        &xlsx_path,
        vec![ImportSheetMapping {
            sheet_name: "FEBRERO 2026".into(),
            target_period: "2026-09".into(),
            selected: true,
            replace_existing: true,
            column_overrides: BTreeMap::new(),
        }],
        ImportExecutionOptions {
            import_month: true,
            import_catalogs: true,
            import_scales: false,
            import_schema: true,
            strategy: "replace".into(),
            legacy_cuadro_area: None,
            expected_file_sha256: Some("hash_incorrecto".into()),
        },
    )
    .unwrap_err();
    assert!(matches!(stale_err, RhError::Conflict(_)));

    // Confirmar con SHA-256 vigente y legacy_cuadro_area = None -> "Sin clasificar"
    let summary = import_workbook_with_options(
        &mut conn,
        &db_path,
        &admin,
        &xlsx_path,
        vec![ImportSheetMapping {
            sheet_name: "FEBRERO 2026".into(),
            target_period: "2026-09".into(),
            selected: true,
            replace_existing: true,
            column_overrides: BTreeMap::new(),
        }],
        ImportExecutionOptions {
            import_month: true,
            import_catalogs: true,
            import_scales: false,
            import_schema: true,
            strategy: "replace".into(),
            legacy_cuadro_area: None,
            expected_file_sha256: Some(a.file_sha256.clone()),
        },
    )
    .unwrap();
    assert_eq!(summary[0].imported_workers, 406);
    assert!(summary[0].backup_path.is_some());

    let schema = get_schema(&conn).unwrap();
    let ab_key = "imp_bono_guardias";
    let ab_schema = schema.iter().find(|c| c.key == ab_key).unwrap();
    assert_eq!(ab_schema.field_type, FieldType::Money);
    assert!(!schema.iter().any(|c| c.excel_col.as_deref() == Some("AA")));

    let page = list_workers_paginated(
        &conn,
        WorkerQuery {
            month_id: summary[0].month_id.clone(),
            search: Some("Dirigente Ficticio 0".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(page.items[0].estamento, "Sin clasificar");
    assert_eq!(page.items[0].calculated_total_cents.0, 531_000);
    // Grupo "X" en médicos no genera hallazgo de normalización
    let med_x = list_workers_paginated(
        &conn,
        WorkerQuery {
            month_id: summary[0].month_id.clone(),
            search: Some("Médico Ficticio 0".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(med_x.items[0].grupo, "X");

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn idempotent_double_merge_preserves_vacants_card_ids_and_audit() {
    let tmp_dir = std::env::temp_dir().join(format!("rh_mrg_{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let db_path = tmp_dir.join("merge.sqlite");
    let mut conn = open_database(&db_path).unwrap();
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;

    let xlsx_path = tmp_dir.join("planilla_merge.xlsx");
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("ENERO 2026").unwrap();
    ws.write_string(0, 0, "PLANTILLA FICTICIA").unwrap();
    ws.write_string(1, 0, "Nombre y Apellidos").unwrap();
    ws.write_string(1, 3, "CI").unwrap();
    ws.write_string(1, 5, "Sal. Escala").unwrap();
    ws.write_string(1, 25, "Total").unwrap();
    ws.write_string(2, 0, "MÉDICOS (4)").unwrap();

    // Trabajador 1 con grupo X1 (auditoría corregible)
    ws.write_string(3, 0, "Persona Merge Uno").unwrap();
    ws.write_string(3, 1, "T").unwrap();
    ws.write_string(3, 2, "X1").unwrap();
    ws.write_string(3, 3, "90010112345").unwrap();
    ws.write_string(3, 4, "Médico").unwrap();
    ws.write_number(3, 5, 4500.0).unwrap();
    ws.write_number(3, 25, 4500.0).unwrap();

    // Trabajador 2 con total descuadrado (auditoría para ignorar)
    ws.write_string(4, 0, "Persona Merge Dos").unwrap();
    ws.write_string(4, 1, "T").unwrap();
    ws.write_string(4, 2, "XV").unwrap();
    ws.write_string(4, 3, "91020254321").unwrap();
    ws.write_string(4, 4, "Médico").unwrap();
    ws.write_number(4, 5, 4500.0).unwrap();
    ws.write_number(4, 25, 4900.0).unwrap();

    // Dos plazas vacantes con CI vacío
    for r in [5_u32, 6_u32] {
        ws.write_string(r, 0, "VACANTE").unwrap();
        ws.write_string(r, 1, "T").unwrap();
        ws.write_string(r, 2, "XV").unwrap();
        ws.write_string(r, 4, "Médico").unwrap();
        ws.write_number(r, 5, 4500.0).unwrap();
        ws.write_number(r, 25, 4500.0).unwrap();
    }
    wb.save(&xlsx_path).unwrap();

    let mappings = vec![ImportSheetMapping {
        sheet_name: "ENERO 2026".into(),
        target_period: "2026-01".into(),
        selected: true,
        replace_existing: false,
        column_overrides: BTreeMap::new(),
    }];
    let opts = ImportExecutionOptions {
        import_month: true,
        import_catalogs: false,
        import_scales: false,
        import_schema: false,
        strategy: "merge".into(),
        legacy_cuadro_area: None,
        expected_file_sha256: None,
    };

    let s1 = import_workbook_with_options(
        &mut conn,
        &db_path,
        &admin,
        &xlsx_path,
        mappings.clone(),
        opts.clone(),
    )
    .unwrap();
    let mid = s1[0].month_id.clone();

    let p1 = list_workers_paginated(
        &conn,
        WorkerQuery {
            month_id: mid.clone(),
            include_vacantes: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(p1.total_count, 4);
    let cid_uno = p1
        .items
        .iter()
        .find(|w| w.ci == "90010112345")
        .unwrap()
        .id_tarjeta;
    assert!(cid_uno.is_some());

    // Aplicar 1 hallazgo e ignorar 1 hallazgo
    let auds = crate::audit::list_audit_items(&conn, Some(&mid)).unwrap();
    let grp_aud = auds
        .iter()
        .find(|a| a.kind == "group_normalized")
        .unwrap()
        .id
        .clone();
    let mis_aud = auds
        .iter()
        .find(|a| a.kind == "total_mismatch")
        .unwrap()
        .id
        .clone();
    let grp_slice = std::slice::from_ref(&grp_aud);
    update_audit_status(&mut conn, &admin, grp_slice, AuditStatus::Applied).unwrap();
    let mis_slice = std::slice::from_ref(&mis_aud);
    update_audit_status(&mut conn, &admin, mis_slice, AuditStatus::Ignored).unwrap();

    // Segundo merge idéntico: NO duplica vacantes, conserva id_tarjeta y estados de auditoría
    import_workbook_with_options(&mut conn, &db_path, &admin, &xlsx_path, mappings, opts).unwrap();
    let p2 = list_workers_paginated(
        &conn,
        WorkerQuery {
            month_id: mid.clone(),
            include_vacantes: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(p2.total_count, 4);
    let uno_card = p2
        .items
        .iter()
        .find(|w| w.ci == "90010112345")
        .unwrap()
        .id_tarjeta;
    assert_eq!(uno_card, cid_uno);
    let auds_after = crate::audit::list_audit_items(&conn, Some(&mid)).unwrap();
    let grp_status = auds_after.iter().find(|a| a.id == grp_aud).unwrap().status;
    assert_eq!(grp_status, AuditStatus::Applied);
    let mis_status = auds_after.iter().find(|a| a.id == mis_aud).unwrap().status;
    assert_eq!(mis_status, AuditStatus::Ignored);

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn column_overrides_validation_and_mode_scale_diffs() {
    let tmp_dir = std::env::temp_dir().join(format!("rh_scl_{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let db_path = tmp_dir.join("scales.sqlite");
    let mut conn = open_database(&db_path).unwrap();
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;

    let xlsx_path = tmp_dir.join("escalas_moda.xlsx");
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("MARZO 2026").unwrap();
    ws.write_string(0, 0, "ESCALAS FICTICIAS").unwrap();
    ws.write_string(1, 0, "Nombre y Apellidos").unwrap();
    ws.write_string(1, 3, "CI").unwrap();
    ws.write_string(1, 5, "Sal. Escala").unwrap();
    ws.write_string(1, 25, "Total").unwrap();
    ws.write_string(2, 0, "MÉDICOS (5)").unwrap();

    // 4 filas con 5200 (moda) y 1 outlier con 9900
    for i in 0..5_u32 {
        let sal = if i < 4 { 5200.0 } else { 9900.0 };
        ws.write_string(3 + i, 0, format!("Doc Moda {i}")).unwrap();
        ws.write_string(3 + i, 1, "T").unwrap();
        ws.write_string(3 + i, 2, "XV").unwrap();
        ws.write_string(3 + i, 3, format!("880101{:05}", i))
            .unwrap();
        ws.write_string(3 + i, 4, "Médico").unwrap();
        ws.write_number(3 + i, 5, sal).unwrap();
        ws.write_number(3 + i, 25, sal).unwrap();
    }
    wb.save(&xlsx_path).unwrap();

    // Override inválido (no letra de columna) debe rechazarse
    let mut bad_ov = BTreeMap::new();
    let mut bad_sheet = BTreeMap::new();
    bad_sheet.insert("nombre".to_string(), "1A".to_string());
    bad_ov.insert("MARZO 2026".to_string(), bad_sheet);
    assert!(matches!(
        analyze_xlsx_with_db(&conn, &xlsx_path, Some(&bad_ov), None),
        Err(RhError::Validation(_))
    ));

    let analysis = analyze_xlsx_with_db(&conn, &xlsx_path, None, None).unwrap();
    let xv_diff = analysis[0]
        .scale_diffs
        .iter()
        .find(|s| s.grupo == "XV")
        .unwrap();
    assert_eq!(xv_diff.detected_cents.0, 520_000);
    assert_eq!(xv_diff.conflict_values_cents.len(), 2);

    import_workbook_with_options(
        &mut conn,
        &db_path,
        &admin,
        &xlsx_path,
        vec![ImportSheetMapping {
            sheet_name: "MARZO 2026".into(),
            target_period: "2026-03".into(),
            selected: true,
            replace_existing: true,
            column_overrides: BTreeMap::new(),
        }],
        ImportExecutionOptions {
            import_month: false,
            import_catalogs: false,
            import_scales: true,
            import_schema: false,
            strategy: "replace".into(),
            legacy_cuadro_area: None,
            expected_file_sha256: Some(analysis[0].file_sha256.clone()),
        },
    )
    .unwrap();

    let scales = crate::service::get_salary_scales(&conn).unwrap();
    let xv = scales.iter().find(|s| s.grupo == "XV").unwrap();
    assert_eq!(xv.salario_escala_cents.0, 520_000);

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn closed_months_danger_confirmations_and_cross_year_card_isolation() {
    let tmp_dir = std::env::temp_dir().join(format!("rh_cls_{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let db_path = tmp_dir.join("closed.sqlite");
    let mut conn = open_database(&db_path).unwrap();
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;

    let m25 = create_empty_month(&conn, &admin, "2025-12", "Diciembre 2025").unwrap();
    let w_a = save_worker(
        &mut conn,
        &admin,
        sample_worker("", &m25.month_id, "80010112345", "Plantilla", "Plantilla"),
    )
    .unwrap();
    assert_eq!(w_a.id_tarjeta, Some(1));

    // Mes 2026-01 ocupado con otro ID, luego cerrado
    let m26_jan = create_empty_month(&conn, &admin, "2026-01", "Enero 2026").unwrap();
    let jan_mid = &m26_jan.month_id;
    let w_jan_in = sample_worker("", jan_mid, "81010154321", "Plantilla", "Plantilla");
    let w_jan = save_worker(&mut conn, &admin, w_jan_in).unwrap();
    assert_eq!(w_jan.id_tarjeta, Some(1));

    let tx = conn.transaction().unwrap();
    save_audit_items(
        &tx,
        &[AuditItem {
            id: "aud-closed-1".into(),
            month_id: m26_jan.month_id.clone(),
            worker_id: Some(w_jan.id.clone()),
            worker_name: w_jan.nombre.clone(),
            ci: w_jan.ci.clone(),
            kind: "group_normalized".into(),
            severity: AuditSeverity::Warning,
            message: "X1 -> XI".into(),
            field_key: Some("grupo".into()),
            current_value: "X1".into(),
            suggested_value: Some("XI".into()),
            status: AuditStatus::Open,
            created_at: chrono::Utc::now().to_rfc3339(),
        }],
    )
    .unwrap();
    tx.commit().unwrap();
    set_month_closed(&conn, &admin, &m26_jan.month_id, true).unwrap();

    // Auditoría en mes cerrado bloqueada incluso para ignorar o reabrir
    let ig_closed = update_audit_status(
        &mut conn,
        &admin,
        &["aud-closed-1".into()],
        AuditStatus::Ignored,
    )
    .unwrap();
    assert_eq!(ig_closed.error_count, 1);
    assert_eq!(ig_closed.ignored_count, 0);

    // Copiar 2025-12 hacia 2026-02 no debe chocar con ID #1 de 2026-01 (re-asigna #2)
    let m26_feb = copy_month(&mut conn, &admin, &m25.month_id, "2026-02", "Febrero 2026").unwrap();
    let feb_rows = list_workers_paginated(
        &conn,
        WorkerQuery {
            month_id: m26_feb.month_id.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(feb_rows.items[0].id_tarjeta, Some(2));

    // resequence_card_ids_for_year respeta el ID #1 del mes cerrado 2026-01
    resequence_card_ids_for_year(&mut conn, &admin, 2026).unwrap();
    let feb_reseq = list_workers_paginated(
        &conn,
        WorkerQuery {
            month_id: m26_feb.month_id.clone(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(feb_reseq.items[0].id_tarjeta, Some(2));

    // save_worker no puede reescribir un ID perteneciente a otro mes
    let mut cross_month = feb_reseq.items[0].clone();
    cross_month.month_id = m25.month_id.clone();
    assert!(matches!(
        save_worker(&mut conn, &admin, cross_month),
        Err(RhError::Conflict(_))
    ));

    // Confirmaciones escritas obligatorias y bloqueo de mes cerrado en Zona Peligrosa
    let jan_id = &m26_jan.month_id;
    let feb_id = &m26_feb.month_id;
    assert!(matches!(
        delete_month_with_backup(&mut conn, &db_path, &admin, feb_id, "borrar"),
        Err(RhError::Validation(_))
    ));
    assert!(matches!(
        delete_month_with_backup(&mut conn, &db_path, &admin, jan_id, "ELIMINAR MES"),
        Err(RhError::MonthClosed(_))
    ));
    assert!(matches!(
        clear_month_with_backup(&mut conn, &db_path, &admin, jan_id, "VACIAR MES"),
        Err(RhError::MonthClosed(_))
    ));
    clear_month_with_backup(&mut conn, &db_path, &admin, feb_id, "VACIAR MES").unwrap();

    let _ = fs::remove_dir_all(&tmp_dir);
}

#[test]
fn catalog_and_schema_protections_with_approved_positions_and_dashboard() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;

    // Registrar "Cuadros" como área de catálogo debe rechazarse
    assert!(matches!(
        save_catalog_item(
            &mut conn,
            &admin,
            CatalogItem {
                id: String::new(),
                catalog_key: "estamentos".into(),
                code: "CUA".into(),
                label: "Cuadros".into(),
                sort_order: 99,
                active: true,
            }
        ),
        Err(RhError::Validation(_))
    ));

    // Crear área temporal y usarla en mes abierto + plazas aprobadas
    let cats = save_catalog_item(
        &mut conn,
        &admin,
        CatalogItem {
            id: "cat-exp-area".into(),
            catalog_key: "estamentos".into(),
            code: "AEXP".into(),
            label: "Área Temporal".into(),
            sort_order: 90,
            active: true,
        },
    )
    .unwrap();
    assert!(cats.iter().any(|c| c.id == "cat-exp-area"));

    let m_open = create_empty_month(&conn, &admin, "2026-04", "Abril 2026").unwrap();
    let open_mid = &m_open.month_id;
    let mut w_exp = sample_worker("", open_mid, "83030312345", "Plantilla", "Plantilla");
    w_exp.estamento = "Área Temporal".into();
    w_exp.es_cuadro = true;
    save_worker(&mut conn, &admin, w_exp).unwrap();

    save_approved_position(
        &conn,
        &admin,
        ApprovedPosition {
            id: String::new(),
            year: 2026,
            area_label: "Área Temporal".into(),
            cargo_label: "".into(),
            approved_count: 5,
            note: "Cuota de prueba".into(),
            updated_at: String::new(),
        },
    )
    .unwrap();

    // Eliminar área usada en plazas aprobadas falla incluso sin workers? aquí tiene ambos
    assert!(matches!(
        delete_catalog_item(&conn, &admin, "cat-exp-area"),
        Err(RhError::Conflict(_))
    ));

    // Renombrar en mes abierto propaga atómicamente a workers y approved_positions
    save_catalog_item(
        &mut conn,
        &admin,
        CatalogItem {
            id: "cat-exp-area".into(),
            catalog_key: "estamentos".into(),
            code: "AEXP".into(),
            label: "Área Experimental".into(),
            sort_order: 90,
            active: true,
        },
    )
    .unwrap();

    // En mes cerrado el renombre queda bloqueado
    set_month_closed(&conn, &admin, &m_open.month_id, true).unwrap();
    assert!(matches!(
        save_catalog_item(
            &mut conn,
            &admin,
            CatalogItem {
                id: "cat-exp-area".into(),
                catalog_key: "estamentos".into(),
                code: "AEXP".into(),
                label: "Área Bloqueada".into(),
                sort_order: 90,
                active: true,
            }
        ),
        Err(RhError::MonthClosed(_))
    ));

    // Plazas aprobadas: cuota específica + cuota general de área sin doble conteo + exclusión de vacantes
    let m_may = create_empty_month(&conn, &admin, "2026-05", "Mayo 2026").unwrap();
    save_approved_position(
        &conn,
        &admin,
        ApprovedPosition {
            id: String::new(),
            year: 2026,
            area_label: "Médicos".into(),
            cargo_label: "Médico Especialista I Grado".into(),
            approved_count: 4,
            note: "Específica".into(),
            updated_at: String::new(),
        },
    )
    .unwrap();
    save_approved_position(
        &conn,
        &admin,
        ApprovedPosition {
            id: String::new(),
            year: 2026,
            area_label: "Médicos".into(),
            cargo_label: "".into(),
            approved_count: 3,
            note: "Resto Médicos".into(),
            updated_at: String::new(),
        },
    )
    .unwrap();
    for ci in ["84010111111", "84010122222"] {
        let mut w = sample_worker("", &m_may.month_id, ci, "Plantilla", "Plantilla");
        w.es_cuadro = true;
        save_worker(&mut conn, &admin, w).unwrap();
    }
    let mid = &m_may.month_id;
    let mut other_cargo = sample_worker("", mid, "84010133333", "Plantilla", "Plantilla");
    other_cargo.cargo = "Médico General".into();
    save_worker(&mut conn, &admin, other_cargo).unwrap();
    let mut vac = sample_worker("", &m_may.month_id, "", "Plantilla", "Plantilla");
    vac.nombre = "Vacante".into();
    vac.plaza_ocupada = false;
    save_worker(&mut conn, &admin, vac).unwrap();

    let ov = get_approved_positions_overview(&conn, 2026, Some(&m_may.month_id)).unwrap();
    // 5 (Área Experimental) + 4 (específica) + 3 (general Médicos) = 12 aprobadas; 3 ocupadas reales en mayo
    assert_eq!(ov.total_approved, 12);
    assert_eq!(ov.total_occupied, 3);
    assert_eq!(ov.total_vacant_registered, 1);

    // Dashboard excluye vacante de count y agrupa cuadros con estamento_con_cuadros
    let mut widgets = crate::service::get_dashboard_widgets(&conn).unwrap();
    widgets.push(DashboardWidget {
        id: "chart-cuadros-test".into(),
        kind: "chart".into(),
        title: "Con Cuadros".into(),
        subtitle: String::new(),
        metric: "count".into(),
        column_key: "total_calculado".into(),
        group_by: Some("estamento_con_cuadros".into()),
        chart_type: Some("bar".into()),
        sort_order: 99,
        filter_key: None,
        filter_value: None,
    });
    save_dashboard_widgets(&mut conn, &admin, widgets).unwrap();
    let dash = compute_dashboard_summary(&conn, &m_may.month_id, None).unwrap();
    let c_kpi = dash
        .kpis
        .iter()
        .find(|k| k.widget_id == "kpi-plazas")
        .unwrap();
    assert_eq!(c_kpi.value, 3);
    let ch = dash
        .charts
        .iter()
        .find(|c| c.widget_id == "chart-cuadros-test")
        .unwrap();
    let cuadros_pt = ch.points.iter().find(|p| p.label == "Cuadros").unwrap();
    assert_eq!(cuadros_pt.raw_value, 2);

    // Columna custom usada por widget o en mes cerrado no puede eliminarse
    save_schema_column(
        &mut conn,
        &admin,
        SchemaColumn {
            key: "ext_bono_cierre".into(),
            label: "Bono Cierre".into(),
            field_type: FieldType::Integer,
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
    let m_closed = create_empty_month(&conn, &admin, "2026-07", "Julio 2026").unwrap();
    let mut wc = sample_worker(
        "",
        &m_closed.month_id,
        "87010112345",
        "Plantilla",
        "Plantilla",
    );
    wc.fields
        .insert("ext_bono_cierre".into(), serde_json::json!(7));
    save_worker(&mut conn, &admin, wc).unwrap();
    set_month_closed(&conn, &admin, &m_closed.month_id, true).unwrap();
    assert!(matches!(
        delete_schema_column(&mut conn, &admin, "ext_bono_cierre"),
        Err(RhError::Conflict(_))
    ));
}

#[test]
fn migration_v5_dedups_card_ids_and_locks_base_schema() {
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
             role TEXT NOT NULL,
             password_hash TEXT NOT NULL,
             recovery_code_hash TEXT,
             can_export INTEGER NOT NULL DEFAULT 0,
             must_change_password INTEGER NOT NULL DEFAULT 0,
             active INTEGER NOT NULL DEFAULT 1,
             created_at TEXT NOT NULL,
             avatar_data TEXT
         );
         CREATE TABLE months (
             month_id TEXT PRIMARY KEY,
             period TEXT NOT NULL UNIQUE,
             label TEXT NOT NULL,
             closed INTEGER NOT NULL DEFAULT 0,
             source_note TEXT NOT NULL DEFAULT '',
             created_at TEXT NOT NULL,
             updated_at TEXT NOT NULL
         );
         CREATE TABLE workers (
             id TEXT PRIMARY KEY,
             month_id TEXT NOT NULL,
             row_order INTEGER NOT NULL DEFAULT 0,
             id_tarjeta INTEGER,
             estamento TEXT NOT NULL,
             nombre TEXT NOT NULL,
             categoria TEXT NOT NULL DEFAULT '',
             grupo TEXT NOT NULL DEFAULT '',
             ci TEXT NOT NULL DEFAULT '',
             plaza TEXT NOT NULL DEFAULT 'Plantilla',
             cargo TEXT NOT NULL DEFAULT '',
             vinculo TEXT NOT NULL DEFAULT 'Plantilla',
             plaza_ocupada INTEGER NOT NULL DEFAULT 1,
             en_mision INTEGER NOT NULL DEFAULT 0,
             es_cuadro INTEGER NOT NULL DEFAULT 0,
             certificado_medico INTEGER NOT NULL DEFAULT 0,
             licencia_maternidad INTEGER NOT NULL DEFAULT 0,
             excel_total_cents INTEGER,
             fields_json TEXT NOT NULL DEFAULT '{}',
             calculated_total_cents INTEGER NOT NULL DEFAULT 0,
             updated_at TEXT NOT NULL
         );
         CREATE TABLE schema_columns (
             key TEXT PRIMARY KEY,
             label TEXT NOT NULL,
             field_type TEXT NOT NULL,
             note TEXT NOT NULL DEFAULT '',
             sort_order INTEGER NOT NULL DEFAULT 0,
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
         INSERT INTO schema_migrations VALUES (1, 'v1', '2025-01-01T00:00:00Z');
         INSERT INTO schema_migrations VALUES (2, 'v2', '2025-01-02T00:00:00Z');
         INSERT INTO schema_migrations VALUES (3, 'v3', '2025-01-03T00:00:00Z');
         INSERT INTO schema_migrations VALUES (4, 'v4', '2025-01-04T00:00:00Z');
         INSERT INTO months VALUES ('m1', '2026-01', 'Enero', 0, '', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');
         INSERT INTO workers (id, month_id, row_order, id_tarjeta, estamento, nombre, ci, plaza, updated_at)
         VALUES
             ('w1', 'm1', 1, 7, 'Médicos', 'Primero', '80010112345', 'Plantilla', '2026-01-01T00:00:00Z'),
             ('w2', 'm1', 2, 7, 'Médicos', 'Duplicado', '80020254321', 'Plantilla', '2026-01-01T00:00:00Z');
         INSERT INTO schema_columns (key, label, field_type, excel_col, locked_base)
         VALUES ('sal_escala', 'Sal. Escala', 'money', 'F', 0);",
    )
    .unwrap();

    run_migrations(&conn).unwrap();

    let card1: Option<i64> = conn
        .query_row("SELECT id_tarjeta FROM workers WHERE id = 'w1'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let card2: Option<i64> = conn
        .query_row("SELECT id_tarjeta FROM workers WHERE id = 'w2'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(card1, Some(7));
    assert_eq!(card2, None);

    let locked: i64 = conn
        .query_row(
            "SELECT locked_base FROM schema_columns WHERE key = 'sal_escala'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(locked, 1);

    let dup_insert = conn.execute(
        "INSERT INTO workers (id, month_id, row_order, id_tarjeta, estamento, nombre, ci, plaza, updated_at)
         VALUES ('w3', 'm1', 3, 7, 'Médicos', 'Tercero', '80030399999', 'Plantilla', '2026-01-01T00:00:00Z')",
        [],
    );
    assert!(dup_insert.is_err());
}

#[test]
fn export_experimental_area_hidden_col_and_formulas_roundtrip() {
    let tmp_dir = std::env::temp_dir().join(format!("rh_exp_rt_{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).unwrap();
    let db_path = tmp_dir.join("export_rt.sqlite");
    let mut conn = open_database(&db_path).unwrap();
    let admin = bootstrap_admin(&mut conn, "root", "Admin", "ClaveSegura2025")
        .unwrap()
        .session
        .user;

    let m = create_empty_month(&conn, &admin, "2026-08", "Agosto 2026").unwrap();
    let mut w = sample_worker("", &m.month_id, "86060612345", "Plantilla", "Plantilla");
    w.estamento = "Área Experimental".into();
    w.fields.insert("sium".into(), serde_json::json!(42_500));
    save_worker(&mut conn, &admin, w).unwrap();

    let out_xlsx = tmp_dir.join("experimental_formulas.xlsx");
    let month_id = m.month_id;
    let scope = ExportScope::SingleMonth { month_id };
    let count = export_workbook_from_db(&conn, &admin, &out_xlsx, scope).unwrap();
    assert_eq!(count, 1);

    let analysis = analyze_xlsx_with_db(&conn, &out_xlsx, None, None).unwrap();
    assert_eq!(analysis.len(), 1);
    assert_eq!(analysis[0].estimated_workers, 1);
    assert_eq!(analysis[0].total_calculated_cents.0, 492_500);
    assert_eq!(analysis[0].total_excel_cents.0, 492_500);
    assert_eq!(analysis[0].reconciliation_diff_cents.0, 0);
    assert_eq!(
        analysis[0].preview_workers[0].estamento,
        "Área Experimental"
    );

    let _ = fs::remove_dir_all(&tmp_dir);
}
