use calamine::Data;
use rusqlite::Connection;
use std::collections::BTreeMap;

use crate::audit::audit_month_workers;
use crate::auth::{
    bootstrap_admin, change_password_with_recovery, login, require_admin, require_can_export,
    reset_password_with_recovery_code,
};
use crate::ci::{normalize_grupo, validate_period, Ci11};
use crate::db::run_migrations;
use crate::excel::{classify_separator, parse_sheet_rows, SeparatorKind};
use crate::models::{Role, WorkerRecord};
use crate::money::MoneyCents;
use crate::service::{
    apply_salary_scales_to_open_months, compare_months, copy_month, create_empty_month,
};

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
fn auth_bootstrap_recovery_code_and_rbac() {
    let conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();

    let admin = bootstrap_admin(&conn, "admin_test", "Administrador", "ClaveSegura2025").unwrap();
    assert_eq!(admin.role, Role::Admin);
    assert!(admin.must_change_password);
    assert!(require_admin(&admin).is_ok());

    let recovery = change_password_with_recovery(&conn, &admin.id, "NuevaClave2026!").unwrap();
    assert!(recovery.len() >= 20);

    // Usar código una vez funciona
    reset_password_with_recovery_code(&conn, "admin_test", &recovery, "FinalClave2027!").unwrap();
    let logged = login(&conn, "admin_test", "FinalClave2027!").unwrap();
    assert!(!logged.must_change_password);

    // Reutilizar el mismo código falla (un solo uso)
    assert!(
        reset_password_with_recovery_code(&conn, "admin_test", &recovery, "OtraClave9999").is_err()
    );

    let mut reader = logged.clone();
    reader.role = Role::Reader;
    reader.can_export = false;
    assert!(require_admin(&reader).is_err());
    assert!(require_can_export(&reader).is_err());
    reader.can_export = true;
    assert!(require_can_export(&reader).is_ok());
}

#[test]
fn months_copy_and_closed_month_protection() {
    let mut conn = Connection::open_in_memory().unwrap();
    run_migrations(&conn).unwrap();
    let admin = bootstrap_admin(&conn, "root", "Admin", "ClaveSegura2025").unwrap();

    assert!(validate_period("2025-02").is_ok());
    assert!(validate_period("2025-13").is_err());

    let m1 = create_empty_month(&conn, &admin, "2025-01", "Enero 2025").unwrap();
    let m2 = copy_month(&mut conn, &admin, &m1.month_id, "2025-02", "Febrero 2025").unwrap();
    assert_ne!(m1.month_id, m2.month_id);

    // Cerrar enero y actualizar escala no debe tocar enero
    conn.execute(
        "UPDATE months SET closed = 1 WHERE month_id = ?1",
        [&m1.month_id],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO salary_scales (grupo, salario_escala_cents, description, sort_order) VALUES ('XV', 580000, '', 1)",
        [],
    )
    .unwrap();
    let updated = apply_salary_scales_to_open_months(&mut conn, &admin).unwrap();
    assert_eq!(updated, 0);
}

#[test]
fn audit_and_comparison_detect_duplicates_and_movements() {
    let w1 = WorkerRecord {
        id: "1".into(),
        month_id: "m1".into(),
        row_order: 1,
        estamento: "Médicos".into(),
        nombre: "Luis Ficticio".into(),
        categoria: "T".into(),
        grupo: "XV".into(),
        ci: "90010112345".into(),
        cargo: "Médico".into(),
        vinculo: "Plantilla".into(),
        plaza_ocupada: true,
        en_mision: false,
        excel_total_cents: Some(MoneyCents(450_000)),
        fields: BTreeMap::new(),
        calculated_total_cents: MoneyCents(450_000),
        updated_at: String::new(),
    };
    let mut w2 = w1.clone();
    w2.id = "2".into();
    w2.calculated_total_cents = MoneyCents(500_000);

    let audit = audit_month_workers("m1", &[w1.clone(), w2.clone()]);
    assert!(audit.iter().any(|a| a.kind == "duplicate_ci"));

    let report = compare_months("m1", "m2", &[w1], &[w2]);
    assert_eq!(report.movements.len(), 1);
    assert_eq!(report.movements[0].kind, "cambio");
    assert_eq!(report.movements[0].delta_cents.0, 50_000);
}
