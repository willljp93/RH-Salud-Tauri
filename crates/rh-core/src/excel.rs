use calamine::{open_workbook_auto, Data, Reader};
use chrono::Utc;
use rust_xlsxwriter::{Color, Format, FormatAlign, Workbook};
use std::collections::BTreeMap;
use std::path::Path;
use uuid::Uuid;

use crate::ci::{normalize_grupo, Ci11};
use crate::error::{RhError, RhResult};
use crate::models::{
    AuditItem, AuditSeverity, AuditStatus, MonthRecord, SheetPreview, WorkerRecord, ESTAMENTOS,
};
use crate::money::MoneyCents;

/// Mapa oficial de columnas de la hoja tipo `FEBRERO` (índices 0-based).
/// A=nombre, B=cat, C=grupo, D=ci, E=cargo, F=sal_escala, G=antig_anios (oculta),
/// H=antiguedad, I-L=antig_1..4, M=cond_laborables, N=cond_especiales, O=sium (oculta),
/// P=maestria, Q=cat_docente, R=prov_r, S=prov_s, T=as_doc (oculta), U=pac_hosp,
/// V=c_espc, W=g_elec (oculta), X=ptes_hosp_x (oculta), Y=guayabo, Z=total_excel, AA=ignorar.
pub const MONEY_COLUMN_MAP: &[(usize, &str)] = &[
    (5, "sal_escala"),
    (7, "antiguedad"),
    (8, "antig_1"),
    (9, "antig_2"),
    (10, "antig_3"),
    (11, "antig_4"),
    (12, "cond_laborables"),
    (13, "cond_especiales"),
    (14, "sium"),
    (15, "maestria"),
    (16, "cat_docente"),
    (17, "prov_r"),
    (18, "prov_s"),
    (19, "as_doc"),
    (20, "pac_hosp"),
    (21, "c_espc"),
    (22, "g_elec"),
    (23, "ptes_hosp_x"),
    (24, "guayabo"),
];

pub struct ParsedSheetResult {
    pub workers: Vec<WorkerRecord>,
    pub audit_items: Vec<AuditItem>,
    pub separators_skipped: usize,
    pub detected_separators: Vec<String>,
    pub total_excel_cents: MoneyCents,
    pub total_calculated_cents: MoneyCents,
}

fn cell_to_text(cell: &Data) -> String {
    match cell {
        Data::String(s) => s.trim().to_string(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => {
            if f.fract() == 0.0 {
                format!("{f:.0}")
            } else {
                format!("{f}")
            }
        }
        Data::Bool(b) => if *b { "Sí" } else { "No" }.to_string(),
        _ => String::new(),
    }
}

fn fold_diacritic(c: char) -> char {
    match c {
        'á' | 'à' | 'ä' | 'â' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'ñ' => 'n',
        other => other,
    }
}

fn normalize_separator_text(raw: &str) -> String {
    let mut normalized = String::with_capacity(raw.len());
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                normalized.push(' ');
                prev_space = true;
            }
            continue;
        }
        for lower in ch.to_lowercase() {
            normalized.push(fold_diacritic(lower));
        }
        prev_space = false;
    }
    normalized.trim_end().to_string()
}

fn is_edge_count_char(c: char) -> bool {
    c.is_ascii_digit()
        || c.is_whitespace()
        || matches!(c, '(' | ')' | '[' | ']' | '-' | ':' | '.' | ',')
}

/// Detecta si una fila es separadora de estamento o subsección de vínculo (Pluriempleo / Contrato Determinado).
/// Regla: sin Cat, sin CI, sin Cargo y sin Salario Escala, pero con texto en columna A.
pub fn classify_separator(
    col_a: &str,
    col_b: &str,
    col_d: &str,
    col_e: &str,
    col_f: &str,
) -> Option<SeparatorKind> {
    let a = col_a.trim();
    if a.is_empty() {
        return None;
    }
    let has_data = !col_b.trim().is_empty()
        || !col_d.trim().is_empty()
        || !col_e.trim().is_empty()
        || !col_f.trim().is_empty();
    if has_data {
        return None;
    }

    let norm = normalize_separator_text(a);
    let cleaned = norm.trim_matches(is_edge_count_char);
    if cleaned.is_empty() {
        return None;
    }
    if cleaned.contains("pluriempleo") {
        return Some(SeparatorKind::Vinculo("Pluriempleo".to_string()));
    }
    if cleaned.contains("contrato determinado") {
        return Some(SeparatorKind::Vinculo("Contrato Determinado".to_string()));
    }
    if cleaned.contains("mision") {
        return Some(SeparatorKind::Vinculo("Misión".to_string()));
    }
    // Filas de resumen ("TOTAL MÉDICOS") se ignoran sin alterar el estamento vigente.
    if cleaned.contains("total") || cleaned.contains("resumen") || cleaned.contains("subtot") {
        return Some(SeparatorKind::Ignore);
    }
    for est in ESTAMENTOS {
        let est_norm = normalize_separator_text(est);
        if cleaned.contains(&est_norm) {
            return Some(SeparatorKind::Estamento((*est).to_string()));
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeparatorKind {
    Estamento(String),
    Vinculo(String),
    Ignore,
}

fn parse_money_cell(cell: &Data) -> Result<MoneyCents, String> {
    match cell {
        Data::Empty => Ok(MoneyCents::ZERO),
        Data::Int(i) => MoneyCents::from_units_and_cents(*i, 0).map_err(|e| e.to_string()),
        Data::Float(f) => MoneyCents::from_excel_f64_checked(*f).map_err(|e| e.to_string()),
        Data::String(s) => {
            let t = s.trim();
            if t.is_empty() || t == "-" {
                Ok(MoneyCents::ZERO)
            } else {
                MoneyCents::parse_cuban(t).map_err(|e| e.to_string())
            }
        }
        Data::Error(e) => Err(format!("Error Excel en celda monetaria: {e:?}")),
        other => Err(format!("Tipo de celda inesperado para importe: {other:?}")),
    }
}

pub fn preview_xlsx(path: &Path) -> RhResult<Vec<SheetPreview>> {
    let mut wb = open_workbook_auto(path).map_err(|e| RhError::ExcelRead(e.to_string()))?;
    let sheet_names = wb.sheet_names().to_vec();
    let mut previews = Vec::new();

    for name in sheet_names {
        let range = wb
            .worksheet_range(&name)
            .map_err(|e| RhError::ExcelRead(format!("Hoja '{name}': {e}")))?;
        let rows: Vec<Vec<Data>> = range.rows().map(|r| r.to_vec()).collect();
        let parsed = parse_sheet_rows("preview", &rows);
        let sample_rows = parsed
            .workers
            .iter()
            .take(5)
            .map(|w| format!("{} · {} · {}", w.estamento, w.nombre, w.ci))
            .collect();
        previews.push(SheetPreview {
            detected_period: detect_month_from_sheet_name(&name),
            sheet_name: name,
            estimated_workers: parsed.workers.len(),
            detected_separators: parsed.detected_separators,
            total_calculated_cents: parsed.total_calculated_cents,
            total_excel_cents: parsed.total_excel_cents,
            audit_warnings: parsed.audit_items.len(),
            sample_rows,
        });
    }
    Ok(previews)
}

/// Lee y procesa una sola hoja `.xlsx` desde `rh-core` (evita dependencias `calamine` en la capa UI).
pub fn read_sheet_for_import(
    path: &Path,
    sheet_name: &str,
    month_id: &str,
) -> RhResult<ParsedSheetResult> {
    let mut wb = open_workbook_auto(path).map_err(|e| RhError::ExcelRead(e.to_string()))?;
    let range = wb
        .worksheet_range(sheet_name)
        .map_err(|e| RhError::ExcelRead(format!("Hoja '{sheet_name}': {e}")))?;
    let rows: Vec<Vec<Data>> = range.rows().map(|r| r.to_vec()).collect();
    Ok(parse_sheet_rows(month_id, &rows))
}

pub fn detect_month_from_sheet_name(name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    let month = [
        ("enero", "01"),
        ("febrero", "02"),
        ("marzo", "03"),
        ("abril", "04"),
        ("mayo", "05"),
        ("junio", "06"),
        ("julio", "07"),
        ("agosto", "08"),
        ("septiembre", "09"),
        ("setiembre", "09"),
        ("octubre", "10"),
        ("noviembre", "11"),
        ("diciembre", "12"),
    ]
    .iter()
    .find(|(k, _)| lower.contains(k))
    .map(|(_, m)| *m)?;

    // Busca año 4 dígitos si aparece en el nombre de hoja; si no, None para pedir al usuario.
    let year = lower
        .split(|c: char| !c.is_ascii_digit())
        .find(|s| s.len() == 4 && s.starts_with("20"));
    year.map(|y| format!("{y}-{month}"))
}

/// Procesa las filas desde fila 3 (índice 2) respetando la estructura oficial FEBRERO.
pub fn parse_sheet_rows(month_id: &str, rows: &[Vec<Data>]) -> ParsedSheetResult {
    let mut workers = Vec::new();
    let mut audit_items = Vec::new();
    let mut detected_separators = Vec::new();
    let mut separators_skipped = 0_usize;
    let mut current_estamento = "Sin clasificar".to_string();
    let mut current_vinculo = "Plantilla".to_string();
    let mut total_excel = MoneyCents::ZERO;
    let mut total_calc = MoneyCents::ZERO;
    let now = Utc::now().to_rfc3339();

    for (idx, row) in rows.iter().enumerate().skip(2) {
        let get = |c: usize| row.get(c).unwrap_or(&Data::Empty);
        let col_a = cell_to_text(get(0));
        let col_b = cell_to_text(get(1));
        let col_c = cell_to_text(get(2));
        let col_d_cell = get(3);
        let col_d_text = cell_to_text(col_d_cell);
        let col_e = cell_to_text(get(4));
        let col_f = cell_to_text(get(5));

        if col_a.is_empty() && col_b.is_empty() && col_d_text.is_empty() && col_e.is_empty() {
            continue;
        }

        if let Some(sep) = classify_separator(&col_a, &col_b, &col_d_text, &col_e, &col_f) {
            separators_skipped += 1;
            match sep {
                SeparatorKind::Estamento(est) => {
                    current_estamento = est.clone();
                    current_vinculo = "Plantilla".to_string();
                    if !detected_separators.contains(&est) {
                        detected_separators.push(est);
                    }
                }
                SeparatorKind::Vinculo(vin) => {
                    current_vinculo = vin.clone();
                    if !detected_separators.contains(&vin) {
                        detected_separators.push(vin);
                    }
                }
                SeparatorKind::Ignore => {}
            }
            continue;
        }

        let worker_id = Uuid::new_v4().to_string();
        let (grupo_norm, grupo_warn) = normalize_grupo(&col_c);
        if let Some(msg) = grupo_warn {
            audit_items.push(AuditItem {
                id: Uuid::new_v4().to_string(),
                month_id: month_id.to_string(),
                worker_id: Some(worker_id.clone()),
                worker_name: col_a.clone(),
                ci: col_d_text.clone(),
                kind: "group_normalized".to_string(),
                severity: AuditSeverity::Warning,
                message: msg,
                field_key: Some("grupo".to_string()),
                current_value: col_c.clone(),
                suggested_value: Some(grupo_norm.clone()),
                status: AuditStatus::Open,
                created_at: now.clone(),
            });
        }

        let ci_string = match col_d_cell {
            Data::Float(f) => match Ci11::from_excel_numeric(*f) {
                Ok(ci) => ci.into_inner(),
                Err(e) => {
                    audit_items.push(AuditItem {
                        id: Uuid::new_v4().to_string(),
                        month_id: month_id.to_string(),
                        worker_id: Some(worker_id.clone()),
                        worker_name: col_a.clone(),
                        ci: col_d_text.clone(),
                        kind: "invalid_ci".to_string(),
                        severity: AuditSeverity::Error,
                        message: e.to_string(),
                        field_key: Some("ci".to_string()),
                        current_value: col_d_text.clone(),
                        suggested_value: None,
                        status: AuditStatus::Open,
                        created_at: now.clone(),
                    });
                    col_d_text.clone()
                }
            },
            Data::Int(i) => match Ci11::from_excel_numeric(*i as f64) {
                Ok(ci) => ci.into_inner(),
                Err(e) => {
                    audit_items.push(AuditItem {
                        id: Uuid::new_v4().to_string(),
                        month_id: month_id.to_string(),
                        worker_id: Some(worker_id.clone()),
                        worker_name: col_a.clone(),
                        ci: col_d_text.clone(),
                        kind: "invalid_ci".to_string(),
                        severity: AuditSeverity::Error,
                        message: e.to_string(),
                        field_key: Some("ci".to_string()),
                        current_value: col_d_text.clone(),
                        suggested_value: None,
                        status: AuditStatus::Open,
                        created_at: now.clone(),
                    });
                    col_d_text.clone()
                }
            },
            _ => match Ci11::parse(&col_d_text) {
                Ok(ci) => ci.into_inner(),
                Err(e) => {
                    audit_items.push(AuditItem {
                        id: Uuid::new_v4().to_string(),
                        month_id: month_id.to_string(),
                        worker_id: Some(worker_id.clone()),
                        worker_name: col_a.clone(),
                        ci: col_d_text.clone(),
                        kind: "invalid_ci".to_string(),
                        severity: AuditSeverity::Error,
                        message: e.to_string(),
                        field_key: Some("ci".to_string()),
                        current_value: col_d_text.clone(),
                        suggested_value: None,
                        status: AuditStatus::Open,
                        created_at: now.clone(),
                    });
                    col_d_text.clone()
                }
            },
        };

        let mut fields = BTreeMap::new();
        // Columna G: antigüedad años (oculta, no suma al total monetario)
        let antig_anios = cell_to_text(get(6));
        if !antig_anios.is_empty() {
            fields.insert("antig_anios".to_string(), serde_json::json!(antig_anios));
        }

        // Todas las columnas monetarias (incluyendo ocultas y sin encabezado) suman al total.
        let mut row_calc = MoneyCents::ZERO;
        for &(col_idx, key) in MONEY_COLUMN_MAP {
            match parse_money_cell(get(col_idx)) {
                Ok(m) => {
                    fields.insert(key.to_string(), serde_json::json!(m.0));
                    row_calc = row_calc + m;
                }
                Err(err_msg) => {
                    // Nunca cero silencioso: registrar error en auditoría.
                    audit_items.push(AuditItem {
                        id: Uuid::new_v4().to_string(),
                        month_id: month_id.to_string(),
                        worker_id: Some(worker_id.clone()),
                        worker_name: col_a.clone(),
                        ci: ci_string.clone(),
                        kind: "invalid_money".to_string(),
                        severity: AuditSeverity::Error,
                        message: format!(
                            "Fila {}: importe inválido en '{key}' ({err_msg}). No se asignó cero silencioso.",
                            idx + 1
                        ),
                        field_key: Some(key.to_string()),
                        current_value: cell_to_text(get(col_idx)),
                        suggested_value: None,
                        status: AuditStatus::Open,
                        created_at: now.clone(),
                    });
                }
            }
        }

        // Columna Z: total Excel — nunca se importa como fijo, solo para auditar cuadre.
        let excel_total_cents = match get(25) {
            Data::Empty => None,
            cell => parse_money_cell(cell).ok(),
        };
        if let Some(et) = excel_total_cents {
            total_excel = total_excel + et;
            if et != row_calc {
                audit_items.push(AuditItem {
                    id: Uuid::new_v4().to_string(),
                    month_id: month_id.to_string(),
                    worker_id: Some(worker_id.clone()),
                    worker_name: col_a.clone(),
                    ci: ci_string.clone(),
                    kind: "total_mismatch".to_string(),
                    severity: AuditSeverity::Error,
                    message: format!(
                        "Calculado ({}) difiere de columna Z ({}).",
                        row_calc.format_cuban(),
                        et.format_cuban()
                    ),
                    field_key: Some("total_calculado".to_string()),
                    current_value: et.format_cuban(),
                    suggested_value: Some(row_calc.format_cuban()),
                    status: AuditStatus::Open,
                    created_at: now.clone(),
                });
            }
        }

        total_calc = total_calc + row_calc;
        let is_mision = current_vinculo.to_lowercase().contains("misión")
            || col_e.to_lowercase().contains("misión");

        workers.push(WorkerRecord {
            id: worker_id,
            month_id: month_id.to_string(),
            row_order: idx as i64,
            estamento: current_estamento.clone(),
            nombre: col_a,
            categoria: col_b,
            grupo: grupo_norm,
            ci: ci_string,
            cargo: col_e,
            vinculo: current_vinculo.clone(),
            plaza_ocupada: !col_d_text.is_empty(),
            en_mision: is_mision,
            excel_total_cents,
            fields,
            calculated_total_cents: row_calc,
            updated_at: now.clone(),
        });
    }

    ParsedSheetResult {
        workers,
        audit_items,
        separators_skipped,
        detected_separators,
        total_excel_cents: total_excel,
        total_calculated_cents: total_calc,
    }
}

/// Exporta libro real `.xlsx` mediante `rust_xlsxwriter` recreando encabezados combinados,
/// separadores de estamento, colores institucionales y formatos cubanos.
pub fn export_months_to_xlsx(
    path: &Path,
    sheets: &[(MonthRecord, Vec<WorkerRecord>)],
) -> RhResult<()> {
    let mut wb = Workbook::new();

    let header_fmt = Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x0F4C66))
        .set_align(FormatAlign::Center)
        .set_border(rust_xlsxwriter::FormatBorder::Thin);

    let sep_fmt = Format::new()
        .set_bold()
        .set_font_color(Color::RGB(0x0F4C66))
        .set_background_color(Color::RGB(0xDCEEF3))
        .set_border(rust_xlsxwriter::FormatBorder::Thin);

    let money_fmt = Format::new()
        .set_num_format("#,##0.00")
        .set_align(FormatAlign::Right);

    let text_fmt = Format::new().set_align(FormatAlign::Left);

    let headers = [
        "Nombre y apellidos",
        "Cat",
        "Grupo",
        "CI",
        "Cargo actual",
        "Sal. Escala",
        "Antig. años",
        "Antigüedad",
        "Antigüedad 1",
        "Antigüedad 2",
        "Antigüedad 3",
        "Antigüedad 4",
        "Cond. Lab.",
        "Cond. Esp.",
        "SIUM",
        "Maestría",
        "Cat. Docente",
        "Prov. R",
        "Prov. S",
        "A.S. DOC",
        "Pac. Hosp.",
        "C. ESPC",
        "G. ELEC",
        "Ptes. Hosp",
        "Guayabo",
        "Total a cobrar",
    ];

    for (month, workers) in sheets {
        let sheet = wb.add_worksheet();
        let tab_name = month.label.chars().take(31).collect::<String>();
        sheet
            .set_name(&tab_name)
            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;

        // Fila 1 combinada: título institucional
        let title = format!("PLANTILLA Y NÓMINA — {}", month.label.to_uppercase());
        sheet
            .merge_range(0, 0, 0, 25, &title, &header_fmt)
            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;

        // Fila 2: encabezados de columna
        for (c, h) in headers.iter().enumerate() {
            sheet
                .write_string_with_format(1, c as u16, *h, &header_fmt)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
        }
        sheet.set_column_width(0, 32.0).ok();
        sheet.set_column_width(3, 15.0).ok();
        sheet.set_column_width(4, 28.0).ok();

        let mut row_cursor: u32 = 2;
        let mut last_estamento = String::new();

        for w in workers {
            if w.estamento != last_estamento {
                last_estamento = w.estamento.clone();
                let count = workers
                    .iter()
                    .filter(|x| x.estamento == last_estamento)
                    .count();
                sheet
                    .merge_range(
                        row_cursor,
                        0,
                        row_cursor,
                        25,
                        &format!("{} ({})", last_estamento.to_uppercase(), count),
                        &sep_fmt,
                    )
                    .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                row_cursor += 1;
            }

            sheet
                .write_string_with_format(row_cursor, 0, &w.nombre, &text_fmt)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
            sheet
                .write_string_with_format(row_cursor, 1, &w.categoria, &text_fmt)
                .ok();
            sheet
                .write_string_with_format(row_cursor, 2, &w.grupo, &text_fmt)
                .ok();
            // Guardar CI como texto de 11 dígitos para jamás perder ceros iniciales.
            sheet
                .write_string_with_format(row_cursor, 3, &w.ci, &text_fmt)
                .ok();
            sheet
                .write_string_with_format(row_cursor, 4, &w.cargo, &text_fmt)
                .ok();

            for &(col_idx, key) in MONEY_COLUMN_MAP {
                let cents = w.fields.get(key).and_then(|v| v.as_i64()).unwrap_or(0);
                sheet
                    .write_number_with_format(
                        row_cursor,
                        col_idx as u16,
                        MoneyCents(cents).to_excel_f64(),
                        &money_fmt,
                    )
                    .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
            }

            sheet
                .write_number_with_format(
                    row_cursor,
                    25,
                    w.calculated_total_cents.to_excel_f64(),
                    &money_fmt,
                )
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;

            row_cursor += 1;
        }
    }

    wb.save(path)
        .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
    Ok(())
}
