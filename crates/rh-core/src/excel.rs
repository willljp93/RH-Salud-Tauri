use calamine::{open_workbook_auto, Data, Reader};
use chrono::{NaiveDate, Utc};
use rusqlite::{params, Connection};
use rust_xlsxwriter::{Color, Format, FormatAlign, FormatBorder, Workbook};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;
use uuid::Uuid;

use crate::audit::{audit_month_workers, save_audit_items};
use crate::auth::{record_auth_audit, require_admin, require_can_export};
use crate::ci::{normalize_grupo, validate_period, Ci11};
use crate::db::{create_verified_backup, sha256_hex};
use crate::error::{RhError, RhResult};
use crate::models::{
    AuditItem, AuditSeverity, AuditStatus, CatalogItem, ExcelDetectedColumn, ExcelDiffSummary,
    ExcelPreviewWorker, ExcelScaleDiff, ExcelSheetAnalysis, ExportScope, FieldType,
    ImportExecutionOptions, ImportSheetMapping, ImportSummary, MonthRecord, SchemaColumn,
    SheetPreview, UserAccount, WorkerRecord, ESTAMENTOS,
};
use crate::money::MoneyCents;
use crate::service::{get_catalogs, get_schema, list_months, load_month_workers};

pub const EXPORT_COL_PLAZA_OCUPADA: &str = "Plaza cubierta";
pub const EXPORT_COL_EN_MISION: &str = "En misión";

/// Mapa oficial de columnas de la hoja heredada tipo `FEBRERO` (índices 0-based).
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
    pub detected_columns: Vec<ExcelDetectedColumn>,
    pub separators_skipped: usize,
    pub detected_separators: Vec<String>,
    pub total_excel_cents: MoneyCents,
    pub total_calculated_cents: MoneyCents,
    pub row_errors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeparatorKind {
    Estamento(String),
    CuadroSection,
    Vinculo(String),
    Ignore,
}

fn excel_col_to_index(col: &str) -> Option<usize> {
    let trimmed = col.trim().to_uppercase();
    if trimmed.is_empty() || !trimmed.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let mut idx = 0_usize;
    for ch in trimmed.bytes() {
        idx = idx * 26 + ((ch - b'A') as usize + 1);
    }
    idx.checked_sub(1)
}

fn index_to_excel_col(mut idx: usize) -> String {
    let mut out = String::new();
    loop {
        let rem = idx % 26;
        out.insert(0, (b'A' + rem as u8) as char);
        if idx < 26 {
            break;
        }
        idx = idx / 26 - 1;
    }
    out
}

fn resolve_col_index(key: &str, default_idx: usize, overrides: &BTreeMap<String, String>) -> usize {
    overrides
        .get(key)
        .and_then(|s| excel_col_to_index(s))
        .unwrap_or(default_idx)
}

pub fn validate_column_overrides(overrides: &BTreeMap<String, String>) -> RhResult<()> {
    let mut seen: HashMap<usize, String> = HashMap::new();
    for (key, letter) in overrides {
        let trimmed = letter.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some(idx) = excel_col_to_index(trimmed) else {
            let msg = format!("Columna Excel inválida '{trimmed}' para el campo '{key}'.");
            return Err(RhError::Validation(msg));
        };
        if idx > 701 {
            let msg = format!(
                "Columna Excel fuera de rango '{trimmed}' para '{key}' (máximo ZZ)."
            );
            return Err(RhError::Validation(msg));
        }
        if let Some(prev_key) = seen.insert(idx, key.clone()) {
            let norm = index_to_excel_col(idx);
            let msg = format!(
                "La columna Excel '{norm}' está asignada simultáneamente a '{prev_key}' y '{key}'."
            );
            return Err(RhError::Validation(msg));
        }
    }
    Ok(())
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

fn strip_trailing_count_label(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(open_pos) = trimmed.rfind('(') {
        if trimmed.ends_with(')') {
            let inside = trimmed[open_pos + 1..trimmed.len() - 1].trim();
            if !inside.is_empty() && inside.chars().all(|c| c.is_ascii_digit()) {
                return trimmed[..open_pos].trim().to_string();
            }
        }
    }
    String::new()
}

pub fn classify_separator_with_areas(
    col_a: &str,
    col_b: &str,
    col_d: &str,
    col_e: &str,
    col_f: &str,
    known_areas: &[String],
) -> Option<SeparatorKind> {
    let a = col_a.trim();
    if a.is_empty() {
        return None;
    }

    let norm = normalize_separator_text(a);
    let cleaned = norm.trim_matches(is_edge_count_char);
    if cleaned.is_empty() {
        return None;
    }

    let core_identity_empty =
        col_b.trim().is_empty() && col_d.trim().is_empty() && col_e.trim().is_empty();
    if core_identity_empty
        && (cleaned.starts_with("subtotal")
            || cleaned.starts_with("total")
            || cleaned.contains("resumen"))
    {
        return Some(SeparatorKind::Ignore);
    }

    let has_data = !core_identity_empty || !col_f.trim().is_empty();
    if has_data {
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
    if cleaned == "cuadros" || cleaned == "cuadro" || cleaned.starts_with("cuadros ") {
        return Some(SeparatorKind::CuadroSection);
    }
    for area in known_areas {
        let area_norm = normalize_separator_text(area);
        if !area_norm.is_empty() && cleaned.contains(&area_norm) {
            return Some(SeparatorKind::Estamento(area.clone()));
        }
    }
    for est in ESTAMENTOS {
        let est_norm = normalize_separator_text(est);
        if cleaned.contains(&est_norm) {
            return Some(SeparatorKind::Estamento((*est).to_string()));
        }
    }
    let custom_banner = strip_trailing_count_label(a);
    if !custom_banner.is_empty() {
        return Some(SeparatorKind::Estamento(custom_banner));
    }
    None
}

/// Detecta si una fila es separadora de área, sección heredada de cuadros, subsección de vínculo
/// o fila de subtotal/resumen. Nunca convierte separadores ni totales en trabajadores.
pub fn classify_separator(
    col_a: &str,
    col_b: &str,
    col_d: &str,
    col_e: &str,
    col_f: &str,
) -> Option<SeparatorKind> {
    classify_separator_with_areas(col_a, col_b, col_d, col_e, col_f, &[])
}

fn is_vacant_row(
    explicit_occupied: Option<bool>,
    nombre: &str,
    ci_text: &str,
    cargo: &str,
) -> bool {
    if let Some(occ) = explicit_occupied {
        return !occ;
    }
    let norm = normalize_separator_text(nombre);
    if norm == "vacante" || norm.starts_with("vacante ") || norm.contains("plaza vacante") {
        return true;
    }
    nombre.trim().is_empty() && ci_text.trim().is_empty() && !cargo.trim().is_empty()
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

fn parse_bool_cell(cell: &Data) -> Result<Option<bool>, String> {
    match cell {
        Data::Empty => Ok(None),
        Data::Bool(b) => Ok(Some(*b)),
        Data::Int(1) => Ok(Some(true)),
        Data::Int(0) => Ok(Some(false)),
        Data::String(s) => {
            let norm = normalize_separator_text(s);
            match norm.as_str() {
                "" => Ok(None),
                "si" | "true" | "1" | "x" => Ok(Some(true)),
                "no" | "false" | "0" => Ok(Some(false)),
                _ => Err(format!("valor booleano inválido '{s}'")),
            }
        }
        other => Err(format!("tipo inesperado para booleano: {other:?}")),
    }
}

fn parse_integer_cell(cell: &Data) -> Result<Option<i64>, String> {
    match cell {
        Data::Empty => Ok(None),
        Data::Int(i) => Ok(Some(*i)),
        Data::Float(f) => {
            if f.is_finite() && f.fract() == 0.0 {
                Ok(Some(*f as i64))
            } else {
                Err(format!("se esperaba un entero, recibido '{f}'"))
            }
        }
        Data::String(s) => {
            let t = s.trim();
            if t.is_empty() || t == "-" {
                Ok(None)
            } else {
                t.parse::<i64>()
                    .map(Some)
                    .map_err(|_| format!("entero inválido '{s}'"))
            }
        }
        other => Err(format!("tipo inesperado para entero: {other:?}")),
    }
}

fn parse_decimal_cell(cell: &Data) -> Result<Option<f64>, String> {
    match cell {
        Data::Empty => Ok(None),
        Data::Int(i) => Ok(Some(*i as f64)),
        Data::Float(f) => {
            if f.is_finite() {
                Ok(Some(*f))
            } else {
                Err("número decimal no finito".to_string())
            }
        }
        Data::String(s) => {
            let t = s.trim();
            if t.is_empty() || t == "-" {
                Ok(None)
            } else {
                t.replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .map(Some)
                    .ok_or_else(|| format!("decimal inválido '{s}'"))
            }
        }
        other => Err(format!("tipo inesperado para decimal: {other:?}")),
    }
}

fn parse_date_cell(cell: &Data) -> Result<Option<String>, String> {
    match cell {
        Data::Empty => Ok(None),
        Data::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                return Ok(None);
            }
            if NaiveDate::parse_from_str(t, "%Y-%m-%d").is_ok() {
                Ok(Some(t.to_string()))
            } else {
                Err(format!("fecha inválida '{s}' (use AAAA-MM-DD)"))
            }
        }
        Data::DateTime(dt) => {
            let days = dt.as_f64().floor() as i64;
            let epoch = NaiveDate::from_ymd_opt(1899, 12, 30)
                .ok_or_else(|| "fecha base Excel inválida".to_string())?;
            epoch
                .checked_add_signed(chrono::Duration::days(days))
                .map(|d| Some(d.format("%Y-%m-%d").to_string()))
                .ok_or_else(|| "fecha serial Excel fuera de rango".to_string())
        }
        other => Err(format!("tipo inesperado para fecha: {other:?}")),
    }
}

fn default_schema() -> Vec<SchemaColumn> {
    let Ok(mem) = Connection::open_in_memory() else {
        return Vec::new();
    };
    if crate::db::run_migrations(&mem).is_err() {
        return Vec::new();
    }
    get_schema(&mem).unwrap_or_default()
}

fn match_header_alias(norm: &str) -> Option<&'static str> {
    match norm {
        "id tarjeta" | "id_tarjeta" | "tarjeta" | "no tarjeta" | "no. tarjeta" => {
            Some("id_tarjeta")
        }
        "nombre y apellidos" | "nombre" | "apellidos y nombre" => Some("nombre"),
        "cat." | "cat" | "categoria" => Some("categoria"),
        "grupo" | "grupo escala" => Some("grupo"),
        "ci" | "carnet" | "carnet de identidad" => Some("ci"),
        "cargo actual" | "cargo" => Some("cargo"),
        "area" | "estamento" => Some("estamento"),
        "vinculo" => Some("vinculo"),
        "plaza" => Some("plaza"),
        "cuadro" | "es cuadro" | "es_cuadro" => Some("es_cuadro"),
        "cert. medico" | "certificado medico" | "cert_medico" | "certificado_medico" => {
            Some("certificado_medico")
        }
        "lic. maternidad"
        | "licencia maternidad"
        | "licencia de maternidad"
        | "licencia_maternidad" => Some("licencia_maternidad"),
        "plaza cubierta" | "plaza_ocupada" | "plaza ocupada" | "cubierta" => {
            Some("__plaza_ocupada")
        }
        "en mision" | "en_mision" => Some("__en_mision"),
        "sal. escala" | "sal escala" | "salario escala" | "sal_escala" => Some("sal_escala"),
        "antig. anos" | "antig anos" | "antiguedad anos" | "antig_anios" => Some("antig_anios"),
        "antiguedad" | "antig" => Some("antiguedad"),
        "antiguedad 1" | "antig 1" | "antig_1" => Some("antig_1"),
        "antiguedad 2" | "antig 2" | "antig_2" => Some("antig_2"),
        "antiguedad 3" | "antig 3" | "antig_3" => Some("antig_3"),
        "antiguedad 4" | "antig 4" | "antig_4" => Some("antig_4"),
        "cond. laborables" | "cond laborables" | "condiciones laborables" | "cond_laborables" => {
            Some("cond_laborables")
        }
        "cond. especiales" | "cond especiales" | "condiciones especiales" | "cond_especiales" => {
            Some("cond_especiales")
        }
        "sium" => Some("sium"),
        "maestria" => Some("maestria"),
        "cat. docente" | "cat docente" | "categoria docente" | "cat_docente" => {
            Some("cat_docente")
        }
        "provisional r" | "prov r" | "prov_r" => Some("prov_r"),
        "provisional s" | "prov s" | "prov_s" => Some("prov_s"),
        "a.s. doc" | "as doc" | "a s doc" | "as_doc" => Some("as_doc"),
        "pac. hospitalizados"
        | "pac hospitalizados"
        | "pacientes hospitalizados"
        | "pac_hosp" => Some("pac_hosp"),
        "c. espc" | "c espc" | "c_espc" => Some("c_espc"),
        "g. elec" | "g elec" | "g_elec" => Some("g_elec"),
        "ptes. hosp (x)" | "ptes hosp (x)" | "ptes hosp x" | "ptes_hosp_x" => {
            Some("ptes_hosp_x")
        }
        "guayabo" => Some("guayabo"),
        "total a cobrar" | "total cobrar" | "total calculado" | "total_calculado" | "total" => {
            Some("total_calculado")
        }
        _ => None,
    }
}

fn infer_column_field_type(header_text: &str, cells: &[&Data]) -> FieldType {
    let hdr_norm = normalize_separator_text(header_text);
    let mut non_empty = 0_usize;
    let mut ci_hits = 0_usize;
    let mut bool_hits = 0_usize;
    let mut date_hits = 0_usize;
    let mut int_hits = 0_usize;
    let mut dec_hits = 0_usize;
    let mut money_hits = 0_usize;

    for cell in cells {
        let raw = cell_to_text(cell);
        let trimmed = raw.trim();
        let is_date = matches!(cell, Data::DateTime(_))
            || (!trimmed.is_empty() && NaiveDate::parse_from_str(trimmed, "%Y-%m-%d").is_ok());
        if trimmed.is_empty() && !matches!(cell, Data::DateTime(_)) {
            continue;
        }
        non_empty += 1;
        if is_date {
            date_hits += 1;
            continue;
        }
        if matches!(cell, Data::Bool(_))
            || matches!(
                normalize_separator_text(trimmed).as_str(),
                "si" | "no" | "true" | "false"
            )
        {
            bool_hits += 1;
            continue;
        }
        if trimmed.len() == 11 && trimmed.chars().all(|c| c.is_ascii_digit()) {
            ci_hits += 1;
        }
        match cell {
            Data::Int(_) => int_hits += 1,
            Data::Float(f) if f.is_finite() => {
                if f.fract() == 0.0 {
                    int_hits += 1;
                } else {
                    dec_hits += 1;
                    money_hits += 1;
                }
            }
            Data::String(s) => {
                let t = s.trim();
                if t.parse::<i64>().is_ok() {
                    int_hits += 1;
                } else if t.replace(',', ".").parse::<f64>().is_ok() {
                    dec_hits += 1;
                    money_hits += 1;
                } else if MoneyCents::parse_cuban(t).is_ok() {
                    money_hits += 1;
                }
            }
            _ => {}
        }
    }

    if hdr_norm.contains("ci") || hdr_norm.contains("carnet") {
        return FieldType::Ci11;
    }
    if hdr_norm.contains("fecha") {
        return FieldType::Date;
    }
    if non_empty == 0 {
        return FieldType::Text;
    }
    if ci_hits == non_empty {
        return FieldType::Ci11;
    }
    if date_hits == non_empty {
        return FieldType::Date;
    }
    if bool_hits == non_empty {
        return FieldType::Boolean;
    }

    let numeric_total = int_hits + dec_hits + money_hits;
    if numeric_total == non_empty {
        if hdr_norm.contains('%')
            || hdr_norm.contains("porc")
            || hdr_norm.contains("tasa")
            || hdr_norm.contains("coef")
        {
            return FieldType::DecimalPercent;
        }
        if dec_hits > 0
            || hdr_norm.contains("sal")
            || hdr_norm.contains("monto")
            || hdr_norm.contains("importe")
            || hdr_norm.contains("bono")
            || hdr_norm.contains("subsid")
            || hdr_norm.contains("total")
            || hdr_norm.contains("cup")
            || hdr_norm.contains("pago")
        {
            return FieldType::Money;
        }
        if int_hits == non_empty
            && (hdr_norm.contains("dia")
                || hdr_norm.contains("ano")
                || hdr_norm.contains("cant")
                || hdr_norm.contains("num")
                || hdr_norm.contains("tarjeta")
                || hdr_norm.contains("id"))
        {
            return FieldType::Integer;
        }
        if money_hits > int_hits {
            return FieldType::Money;
        }
        if int_hits == non_empty {
            return FieldType::Integer;
        }
        return FieldType::DecimalPercent;
    }
    FieldType::Text
}

fn enrich_detected_column_types(
    rows: &[Vec<Data>],
    start_row: usize,
    schema: &[SchemaColumn],
    cols: &mut [ExcelDetectedColumn],
) {
    let type_by_key: HashMap<&str, FieldType> =
        schema.iter().map(|c| (c.key.as_str(), c.field_type)).collect();
    for col in cols.iter_mut() {
        if let Some(ref k) = col.mapped_key {
            if let Some(&ft) = type_by_key.get(k.as_str()) {
                col.inferred_type = Some(ft);
                continue;
            }
        }
        let sample: Vec<&Data> = rows
            .iter()
            .skip(start_row)
            .filter_map(|r| r.get(col.index))
            .take(80)
            .collect();
        col.inferred_type = Some(infer_column_field_type(&col.header_text, &sample));
    }
}

fn detect_header_row_and_map(
    rows: &[Vec<Data>],
    schema: &[SchemaColumn],
) -> Option<(usize, HashMap<String, usize>, Vec<ExcelDetectedColumn>)> {
    if schema.is_empty() {
        return None;
    }
    let money_keys: HashSet<&str> = schema
        .iter()
        .filter(|c| c.sums_to_total && c.field_type == FieldType::Money)
        .map(|c| c.key.as_str())
        .collect();

    for (row_idx, row) in rows.iter().enumerate().take(6) {
        let mut map: HashMap<String, usize> = HashMap::new();
        let mut detected_cols = Vec::new();
        for (idx, cell) in row.iter().enumerate() {
            let raw_text = cell_to_text(cell);
            let norm = normalize_separator_text(&raw_text);
            let mut mapped_key: Option<String> = None;
            if !norm.is_empty() {
                if let Some(alias) = match_header_alias(&norm) {
                    map.entry(alias.to_string()).or_insert(idx);
                    mapped_key = Some(alias.to_string());
                } else {
                    for col in schema {
                        let label_norm = normalize_separator_text(&col.label);
                        let key_norm = normalize_separator_text(&col.key);
                        if norm == label_norm || norm == key_norm {
                            map.entry(col.key.clone()).or_insert(idx);
                            mapped_key = Some(col.key.clone());
                            break;
                        }
                    }
                }
            }
            if !raw_text.is_empty() || mapped_key.is_some() {
                detected_cols.push(ExcelDetectedColumn {
                    index: idx,
                    letter: index_to_excel_col(idx),
                    header_text: raw_text,
                    mapped_key,
                    inferred_type: None,
                });
            }
        }

        let mapped_money_count = map
            .keys()
            .filter(|k| money_keys.contains(k.as_str()))
            .count();
        let missing_il_or_rs = (8..=11)
            .chain(17..=18)
            .any(|idx| row.get(idx).map(cell_to_text).unwrap_or_default().is_empty());
        let looks_like_febrero_positional = map.get("nombre") == Some(&0)
            && map.get("ci") == Some(&3)
            && map.get("sal_escala") == Some(&5)
            && map.get("total_calculado") == Some(&25)
            && missing_il_or_rs;

        if map.contains_key("nombre")
            && map.contains_key("ci")
            && map.contains_key("sal_escala")
            && map.contains_key("total_calculado")
            && mapped_money_count >= 10
            && !looks_like_febrero_positional
        {
            enrich_detected_column_types(rows, row_idx + 1, schema, &mut detected_cols);
            return Some((row_idx, map, detected_cols));
        }
    }
    None
}

fn is_header_hint_cell(raw: &str) -> bool {
    let norm = normalize_separator_text(raw);
    matches!(
        norm.as_str(),
        "nombre"
            | "nombre y apellidos"
            | "apellidos y nombre"
            | "cat."
            | "cat"
            | "categoria"
            | "grupo"
            | "ci"
            | "carnet"
            | "cargo"
            | "cargo actual"
            | "sal. escala"
            | "sal escala"
            | "salario escala"
            | "total"
            | "total a cobrar"
            | "total calculado"
    )
}

fn detect_positional_start_row(rows: &[Vec<Data>]) -> usize {
    let row_score = |idx: usize| -> usize {
        rows.get(idx)
            .map(|r| {
                r.iter()
                    .filter(|c| is_header_hint_cell(&cell_to_text(c)))
                    .count()
            })
            .unwrap_or(0)
    };
    if row_score(1) >= 2 {
        return 2;
    }
    if row_score(0) >= 2 {
        return 1;
    }
    2.min(rows.len())
}

fn build_positional_detected_columns(
    rows: &[Vec<Data>],
    overrides: &BTreeMap<String, String>,
    schema: &[SchemaColumn],
) -> Vec<ExcelDetectedColumn> {
    let start_row = detect_positional_start_row(rows);
    let header_row = if start_row >= 2 {
        rows.get(1).or_else(|| rows.first())
    } else {
        rows.first()
    };
    let mut reverse_map: HashMap<usize, String> = HashMap::new();
    for (k, v) in overrides {
        if let Some(idx) = excel_col_to_index(v) {
            reverse_map.insert(idx, k.clone());
        }
    }
    for col in schema {
        if let Some(ref letter) = col.excel_col {
            if let Some(idx) = excel_col_to_index(letter) {
                reverse_map.entry(idx).or_insert_with(|| col.key.clone());
            }
        }
    }
    let max_row_len = rows.iter().take(12).map(|r| r.len()).max().unwrap_or(26);
    let max_override = reverse_map.keys().copied().max().map(|m| m + 1).unwrap_or(0);
    let max_len = header_row
        .map(|r| r.len())
        .unwrap_or(26)
        .max(max_row_len)
        .max(max_override)
        .max(26);
    let mut cols: Vec<ExcelDetectedColumn> = (0..max_len)
        .map(|idx| {
            let h1 = header_row
                .and_then(|r| r.get(idx))
                .map(cell_to_text)
                .unwrap_or_default();
            let header_text = if !h1.is_empty() {
                h1
            } else {
                rows.first()
                    .and_then(|r| r.get(idx))
                    .map(cell_to_text)
                    .unwrap_or_default()
            };
            ExcelDetectedColumn {
                index: idx,
                letter: index_to_excel_col(idx),
                header_text,
                mapped_key: reverse_map.get(&idx).cloned(),
                inferred_type: None,
            }
        })
        .collect();
    enrich_detected_column_types(rows, start_row, schema, &mut cols);
    cols
}

fn is_base_field_key(key: &str) -> bool {
    matches!(
        key,
        "id_tarjeta"
            | "nombre"
            | "categoria"
            | "grupo"
            | "ci"
            | "cargo"
            | "estamento"
            | "es_cuadro"
            | "vinculo"
            | "plaza"
            | "certificado_medico"
            | "licencia_maternidad"
            | "total_calculado"
    )
}

fn find_unknown_catalog_items(
    month_id: &str,
    workers: &[WorkerRecord],
    catalogs: &[CatalogItem],
) -> Vec<AuditItem> {
    let mut valid_by_key: HashMap<&str, HashSet<String>> = HashMap::new();
    for item in catalogs.iter().filter(|c| c.active) {
        let set = valid_by_key.entry(item.catalog_key.as_str()).or_default();
        set.insert(normalize_separator_text(&item.label));
        if !item.code.trim().is_empty() {
            set.insert(normalize_separator_text(&item.code));
        }
    }
    let now = Utc::now().to_rfc3339();
    let mut items = Vec::new();
    for w in workers {
        let checks = [
            ("estamentos", "estamento", w.estamento.as_str()),
            ("categorias", "categoria", w.categoria.as_str()),
            ("grupos", "grupo", w.grupo.as_str()),
            ("vinculos", "vinculo", w.vinculo.as_str()),
            ("cargos", "cargo", w.cargo.as_str()),
        ];
        for (cat_key, field_key, val) in checks {
            let trimmed = val.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some(allowed) = valid_by_key.get(cat_key) else {
                continue;
            };
            if allowed.is_empty() {
                continue;
            }
            let norm = normalize_separator_text(trimmed);
            if !allowed.contains(&norm) {
                let msg = format!(
                    "Valor '{trimmed}' en '{field_key}' no existe en el catálogo '{cat_key}'."
                );
                items.push(AuditItem {
                    id: Uuid::new_v4().to_string(),
                    month_id: month_id.to_string(),
                    worker_id: Some(w.id.clone()),
                    worker_name: w.nombre.clone(),
                    ci: w.ci.clone(),
                    kind: "unknown_catalog".to_string(),
                    severity: AuditSeverity::Warning,
                    message: msg,
                    field_key: Some(field_key.to_string()),
                    current_value: trimmed.to_string(),
                    suggested_value: None,
                    status: AuditStatus::Open,
                    created_at: now.clone(),
                });
            }
        }
    }
    items
}

pub fn preview_xlsx(path: &Path) -> RhResult<Vec<SheetPreview>> {
    let mut wb = open_workbook_auto(path).map_err(|e| RhError::ExcelRead(e.to_string()))?;
    let sheet_names = wb.sheet_names().to_vec();
    if sheet_names.is_empty() {
        let msg = "El libro Excel no contiene hojas legibles.";
        return Err(RhError::ExcelRead(msg.into()));
    }
    let mut previews = Vec::new();
    let empty_overrides = BTreeMap::new();
    let schema = default_schema();

    for name in sheet_names {
        let range = wb
            .worksheet_range(&name)
            .map_err(|e| RhError::ExcelRead(format!("Hoja '{name}': {e}")))?;
        let rows: Vec<Vec<Data>> = range.rows().map(|r| r.to_vec()).collect();
        let parsed = parse_sheet_rows_with_schema("preview", &rows, &empty_overrides, &schema);
        let sample_rows = parsed
            .workers
            .iter()
            .take(5)
            .map(|w| format!("{} · {} · {} ({})", w.estamento, w.nombre, w.ci, w.plaza))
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
            row_errors: parsed.row_errors.into_iter().take(20).collect(),
        });
    }
    Ok(previews)
}

/// Análisis profundo de libro `.xlsx` con contraste contra los datos actuales de SQLite
/// (diferencias por mes elegido, catálogos nuevos, escalas divergentes, vacantes, cuadros heredados y cuadre).
pub fn analyze_xlsx_with_db(
    conn: &Connection,
    path: &Path,
    overrides_by_sheet: Option<&BTreeMap<String, BTreeMap<String, String>>>,
    target_periods_by_sheet: Option<&BTreeMap<String, String>>,
) -> RhResult<Vec<ExcelSheetAnalysis>> {
    if let Some(ov_map) = overrides_by_sheet {
        for sheet_ov in ov_map.values() {
            validate_column_overrides(sheet_ov)?;
        }
    }
    let file_bytes = std::fs::read(path)?;
    let file_sha256 = sha256_hex(&file_bytes);
    let mut wb = open_workbook_auto(path).map_err(|e| RhError::ExcelRead(e.to_string()))?;
    let sheet_names = wb.sheet_names().to_vec();
    if sheet_names.is_empty() {
        let msg = "El libro Excel no contiene hojas legibles.";
        return Err(RhError::ExcelRead(msg.into()));
    }
    let schema = get_schema(conn)?;
    let catalogs = get_catalogs(conn)?;
    let existing_months = list_months(conn)?;
    let mut current_scales: HashMap<String, i64> = HashMap::new();
    let mut s_stmt = conn.prepare("SELECT grupo, salario_escala_cents FROM salary_scales")?;
    for row in s_stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (g, c) = row?;
        current_scales.insert(g.trim().to_uppercase(), c);
    }
    drop(s_stmt);

    let mut known_areas: HashSet<String> = HashSet::new();
    let mut known_area_labels: Vec<String> = Vec::new();
    let mut known_cargos: HashSet<String> = HashSet::new();
    let mut known_grupos: HashSet<String> = HashSet::new();
    let mut known_cats: HashSet<String> = HashSet::new();
    for item in &catalogs {
        let norm = normalize_separator_text(&item.label);
        let code_norm = normalize_separator_text(&item.code);
        match item.catalog_key.as_str() {
            "estamentos" => {
                known_areas.insert(norm);
                known_area_labels.push(item.label.clone());
            }
            "cargos" => {
                known_cargos.insert(norm);
            }
            "grupos" => {
                known_grupos.insert(norm);
                if !code_norm.is_empty() {
                    known_grupos.insert(code_norm);
                }
            }
            "categorias" => {
                known_cats.insert(norm);
                if !code_norm.is_empty() {
                    known_cats.insert(code_norm);
                }
            }
            _ => {}
        }
    }

    let empty_overrides = BTreeMap::new();
    let mut analyses = Vec::new();

    for name in sheet_names {
        let range = wb
            .worksheet_range(&name)
            .map_err(|e| RhError::ExcelRead(format!("Hoja '{name}': {e}")))?;
        let rows: Vec<Vec<Data>> = range.rows().map(|r| r.to_vec()).collect();
        let sheet_ov = overrides_by_sheet
            .and_then(|m| m.get(&name))
            .unwrap_or(&empty_overrides);
        let parsed = parse_sheet_rows_with_areas(
            "preview",
            &rows,
            sheet_ov,
            &schema,
            &known_area_labels,
        );
        let detected_period = detect_month_from_sheet_name(&name);
        let override_period = target_periods_by_sheet
            .and_then(|m| m.get(&name))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if let Some(ref p) = override_period {
            validate_period(p)?;
        }
        let diff_period = override_period.or_else(|| detected_period.clone());

        let vacant_count = parsed.workers.iter().filter(|w| !w.plaza_ocupada).count();
        let cuadros_count = parsed.workers.iter().filter(|w| w.es_cuadro).count();
        let legacy_cuadro_rows = parsed
            .workers
            .iter()
            .filter(|w| w.es_cuadro && w.estamento == "Sin clasificar")
            .count();

        let mut new_areas = BTreeSet::new();
        let mut new_cargos = BTreeSet::new();
        let mut new_grupos = BTreeSet::new();
        let mut new_categorias = BTreeSet::new();
        let mut scale_freq: BTreeMap<String, BTreeMap<i64, usize>> = BTreeMap::new();

        for w in &parsed.workers {
            let area = w.estamento.trim();
            if !area.is_empty()
                && area != "Sin clasificar"
                && !area.eq_ignore_ascii_case("cuadros")
                && !known_areas.contains(&normalize_separator_text(area))
            {
                new_areas.insert(area.to_string());
            }
            let cargo = w.cargo.trim();
            if !cargo.is_empty() && !known_cargos.contains(&normalize_separator_text(cargo)) {
                new_cargos.insert(cargo.to_string());
            }
            let grp = w.grupo.trim().to_uppercase();
            if !grp.is_empty() && !known_grupos.contains(&normalize_separator_text(&grp)) {
                new_grupos.insert(grp.clone());
            }
            if !grp.is_empty() {
                let sal = w
                    .fields
                    .get("sal_escala")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                if sal > 0 {
                    *scale_freq
                        .entry(grp)
                        .or_default()
                        .entry(sal)
                        .or_insert(0) += 1;
                }
            }
            let cat = w.categoria.trim();
            if !cat.is_empty() && !known_cats.contains(&normalize_separator_text(cat)) {
                new_categorias.insert(cat.to_string());
            }
        }

        let mut scale_diffs = Vec::new();
        for (grupo, freq_map) in scale_freq {
            let worker_count: usize = freq_map.values().sum();
            let conflict_values_cents: Vec<i64> = freq_map.keys().copied().collect();
            let detected_cents = freq_map
                .iter()
                .max_by_key(|(&val, &cnt)| (cnt, val))
                .map(|(&val, _)| val)
                .unwrap_or(0);
            let current_cents = current_scales.get(&grupo).copied();
            if current_cents != Some(detected_cents) || conflict_values_cents.len() > 1 {
                scale_diffs.push(ExcelScaleDiff {
                    grupo,
                    current_cents,
                    detected_cents,
                    conflict_values_cents,
                    worker_count,
                });
            }
        }

        let diff_vs_db = if let Some(ref period) = diff_period {
            let db_month = existing_months.iter().find(|m| &m.period == period);
            let mut new_workers_count = 0_usize;
            let mut updated_workers_count = 0_usize;
            let mut unchanged_workers_count = 0_usize;
            let mut removed_workers_count = 0_usize;
            let mut sample_diffs = Vec::new();

            if let Some(m) = db_month {
                let db_workers = load_month_workers(conn, &m.month_id)?;
                type VacantSlotQueue<'a> =
                    HashMap<(String, String, String), VecDeque<&'a WorkerRecord>>;
                let mut db_by_slot: HashMap<(String, String), &WorkerRecord> = HashMap::new();
                let mut db_vacant_queues: VacantSlotQueue<'_> = HashMap::new();
                for dw in &db_workers {
                    if !dw.ci.trim().is_empty() {
                        db_by_slot.insert((dw.ci.clone(), dw.plaza.clone()), dw);
                    } else if !dw.plaza_ocupada {
                        db_vacant_queues
                            .entry((
                                dw.estamento.clone(),
                                dw.cargo.clone(),
                                dw.plaza.clone(),
                            ))
                            .or_default()
                            .push_back(dw);
                    }
                }
                let mut matched_ids = HashSet::new();
                for pw in &parsed.workers {
                    if pw.ci.trim().is_empty() {
                        if !pw.plaza_ocupada {
                            if let Some(q) = db_vacant_queues.get_mut(&(
                                pw.estamento.clone(),
                                pw.cargo.clone(),
                                pw.plaza.clone(),
                            )) {
                                if let Some(dw) = q.pop_front() {
                                    matched_ids.insert(dw.id.as_str());
                                    unchanged_workers_count += 1;
                                    continue;
                                }
                            }
                        }
                        new_workers_count += 1;
                        continue;
                    }
                    if let Some(dw) = db_by_slot.get(&(pw.ci.clone(), pw.plaza.clone())) {
                        matched_ids.insert(dw.id.as_str());
                        if dw.calculated_total_cents != pw.calculated_total_cents
                            || dw.cargo != pw.cargo
                            || dw.estamento != pw.estamento
                            || dw.grupo != pw.grupo
                        {
                            updated_workers_count += 1;
                            if sample_diffs.len() < 12 {
                                sample_diffs.push(format!(
                                    "Cambio · {} ({}): {} → {} ({})",
                                    pw.nombre,
                                    pw.ci,
                                    dw.calculated_total_cents.format_cuban(),
                                    pw.calculated_total_cents.format_cuban(),
                                    pw.cargo
                                ));
                            }
                        } else {
                            unchanged_workers_count += 1;
                        }
                    } else {
                        new_workers_count += 1;
                        if sample_diffs.len() < 12 {
                            sample_diffs.push(format!(
                                "Alta · {} ({}) en {} — {}",
                                pw.nombre, pw.ci, pw.estamento, pw.cargo
                            ));
                        }
                    }
                }
                for dw in &db_workers {
                    if !matched_ids.contains(dw.id.as_str()) {
                        removed_workers_count += 1;
                        if sample_diffs.len() < 12 {
                            sample_diffs.push(format!(
                                "No en archivo · {} ({}) en {}",
                                dw.nombre, dw.ci, dw.estamento
                            ));
                        }
                    }
                }
            } else {
                new_workers_count = parsed.workers.len();
            }

            Some(ExcelDiffSummary {
                period: period.clone(),
                existing_month_id: db_month.map(|m| m.month_id.clone()),
                existing_month_label: db_month.map(|m| m.label.clone()),
                existing_closed: db_month.map(|m| m.closed).unwrap_or(false),
                new_workers_count,
                updated_workers_count,
                unchanged_workers_count,
                removed_workers_count,
                vacant_count,
                cuadros_count,
                legacy_cuadro_rows,
                new_areas: new_areas.into_iter().collect(),
                new_cargos: new_cargos.into_iter().collect(),
                new_grupos: new_grupos.into_iter().collect(),
                new_categorias: new_categorias.into_iter().collect(),
                sample_diffs,
            })
        } else {
            Some(ExcelDiffSummary {
                period: String::new(),
                existing_month_id: None,
                existing_month_label: None,
                existing_closed: false,
                new_workers_count: parsed.workers.len(),
                updated_workers_count: 0,
                unchanged_workers_count: 0,
                removed_workers_count: 0,
                vacant_count,
                cuadros_count,
                legacy_cuadro_rows,
                new_areas: new_areas.into_iter().collect(),
                new_cargos: new_cargos.into_iter().collect(),
                new_grupos: new_grupos.into_iter().collect(),
                new_categorias: new_categorias.into_iter().collect(),
                sample_diffs: Vec::new(),
            })
        };

        let preview_workers = parsed
            .workers
            .iter()
            .take(600)
            .map(|w| ExcelPreviewWorker {
                row_number: w.row_order as usize + 1,
                id_tarjeta: w.id_tarjeta,
                estamento: w.estamento.clone(),
                nombre: w.nombre.clone(),
                ci: w.ci.clone(),
                plaza: w.plaza.clone(),
                cargo: w.cargo.clone(),
                vinculo: w.vinculo.clone(),
                es_cuadro: w.es_cuadro,
                plaza_ocupada: w.plaza_ocupada,
                en_mision: w.en_mision,
                certificado_medico: w.certificado_medico,
                licencia_maternidad: w.licencia_maternidad,
                calculated_total_cents: w.calculated_total_cents,
            })
            .collect();

        let reconciliation_diff_cents =
            MoneyCents(parsed.total_calculated_cents.0 - parsed.total_excel_cents.0);

        analyses.push(ExcelSheetAnalysis {
            sheet_name: name,
            file_sha256: file_sha256.clone(),
            detected_period,
            estimated_workers: parsed.workers.len(),
            vacant_count,
            cuadros_count,
            legacy_cuadro_rows,
            separators_skipped: parsed.separators_skipped,
            detected_separators: parsed.detected_separators,
            detected_columns: parsed.detected_columns,
            scale_diffs,
            total_calculated_cents: parsed.total_calculated_cents,
            total_excel_cents: parsed.total_excel_cents,
            reconciliation_diff_cents,
            audit_warnings: parsed.audit_items.len(),
            row_errors: parsed.row_errors.into_iter().take(25).collect(),
            diff_vs_db,
            preview_workers,
        });
    }

    Ok(analyses)
}

/// Lee y procesa una sola hoja `.xlsx` desde `rh-core`.
pub fn read_sheet_for_import(
    path: &Path,
    sheet_name: &str,
    month_id: &str,
) -> RhResult<ParsedSheetResult> {
    let overrides = BTreeMap::new();
    read_sheet_for_import_with_overrides(path, sheet_name, month_id, &overrides)
}

pub fn read_sheet_for_import_with_overrides(
    path: &Path,
    sheet_name: &str,
    month_id: &str,
    overrides: &BTreeMap<String, String>,
) -> RhResult<ParsedSheetResult> {
    let schema = default_schema();
    read_sheet_for_import_with_schema(path, sheet_name, month_id, overrides, &schema)
}

pub fn read_sheet_for_import_with_schema(
    path: &Path,
    sheet_name: &str,
    month_id: &str,
    overrides: &BTreeMap<String, String>,
    schema: &[SchemaColumn],
) -> RhResult<ParsedSheetResult> {
    read_sheet_for_import_with_areas(path, sheet_name, month_id, overrides, schema, &[])
}

pub fn read_sheet_for_import_with_areas(
    path: &Path,
    sheet_name: &str,
    month_id: &str,
    overrides: &BTreeMap<String, String>,
    schema: &[SchemaColumn],
    known_areas: &[String],
) -> RhResult<ParsedSheetResult> {
    let mut wb = open_workbook_auto(path).map_err(|e| RhError::ExcelRead(e.to_string()))?;
    let range = wb
        .worksheet_range(sheet_name)
        .map_err(|e| RhError::ExcelRead(format!("Hoja '{sheet_name}': {e}")))?;
    let rows: Vec<Vec<Data>> = range.rows().map(|r| r.to_vec()).collect();
    Ok(parse_sheet_rows_with_areas(
        month_id,
        &rows,
        overrides,
        schema,
        known_areas,
    ))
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

    let year = lower
        .split(|c: char| !c.is_ascii_digit())
        .find(|s| s.len() == 4 && s.starts_with("20"));
    year.map(|y| format!("{y}-{month}"))
}

pub fn parse_sheet_rows(month_id: &str, rows: &[Vec<Data>]) -> ParsedSheetResult {
    let empty = BTreeMap::new();
    parse_sheet_rows_with_overrides(month_id, rows, &empty)
}

pub fn parse_sheet_rows_with_overrides(
    month_id: &str,
    rows: &[Vec<Data>],
    overrides: &BTreeMap<String, String>,
) -> ParsedSheetResult {
    let schema = default_schema();
    parse_sheet_rows_with_schema(month_id, rows, overrides, &schema)
}

/// Procesa filas reconociendo encabezados dinámicos del esquema exportado (A–Z y extra)
/// o cayendo al mapa posicional heredado `FEBRERO` si la hoja no trae encabezados coincidentes.
pub fn parse_sheet_rows_with_schema(
    month_id: &str,
    rows: &[Vec<Data>],
    overrides: &BTreeMap<String, String>,
    schema: &[SchemaColumn],
) -> ParsedSheetResult {
    parse_sheet_rows_with_areas(month_id, rows, overrides, schema, &[])
}

pub fn parse_sheet_rows_with_areas(
    month_id: &str,
    rows: &[Vec<Data>],
    overrides: &BTreeMap<String, String>,
    schema: &[SchemaColumn],
    known_areas: &[String],
) -> ParsedSheetResult {
    if let Some((header_row_idx, mut header_map, mut detected_cols)) =
        detect_header_row_and_map(rows, schema)
    {
        for (k, letter) in overrides {
            if let Some(idx) = excel_col_to_index(letter) {
                header_map.insert(k.clone(), idx);
                if let Some(dc) = detected_cols.iter_mut().find(|c| c.index == idx) {
                    dc.mapped_key = Some(k.clone());
                } else {
                    detected_cols.push(ExcelDetectedColumn {
                        index: idx,
                        letter: index_to_excel_col(idx),
                        header_text: String::new(),
                        mapped_key: Some(k.clone()),
                        inferred_type: None,
                    });
                }
            }
        }
        enrich_detected_column_types(rows, header_row_idx + 1, schema, &mut detected_cols);
        return parse_sheet_rows_by_headers(
            month_id,
            rows,
            header_row_idx + 1,
            schema,
            &header_map,
            detected_cols,
            known_areas,
        );
    }
    let detected_cols = build_positional_detected_columns(rows, overrides, schema);
    parse_sheet_rows_positional(
        month_id,
        rows,
        overrides,
        schema,
        detected_cols,
        known_areas,
    )
}

fn cell_at<'a>(
    header_map: &HashMap<String, usize>,
    row: &'a [Data],
    key: &str,
) -> Option<&'a Data> {
    header_map
        .get(key)
        .map(|&c| row.get(c).unwrap_or(&Data::Empty))
}

struct ParsedCiOutcome {
    ci_string: String,
    missing_ci_occupied: bool,
}

struct CiParseContext<'a> {
    cell: &'a Data,
    raw_text: &'a str,
    vacant: bool,
    row_num: usize,
    worker_name: &'a str,
    worker_id: &'a str,
    month_id: &'a str,
    now: &'a str,
}

fn parse_worker_ci_cell(
    ctx: &CiParseContext<'_>,
    row_errors: &mut Vec<String>,
    audit_items: &mut Vec<AuditItem>,
) -> ParsedCiOutcome {
    let trimmed = ctx.raw_text.trim();
    if trimmed.is_empty() {
        if !ctx.vacant {
            audit_items.push(AuditItem {
                id: Uuid::new_v4().to_string(),
                month_id: ctx.month_id.to_string(),
                worker_id: Some(ctx.worker_id.to_string()),
                worker_name: ctx.worker_name.to_string(),
                ci: String::new(),
                kind: "missing_ci".to_string(),
                severity: AuditSeverity::Error,
                message: "Plaza cubierta sin Carnet de Identidad (Sin CI).".to_string(),
                field_key: Some("ci".to_string()),
                current_value: String::new(),
                suggested_value: None,
                status: AuditStatus::Open,
                created_at: ctx.now.to_string(),
            });
            return ParsedCiOutcome {
                ci_string: String::new(),
                missing_ci_occupied: true,
            };
        }
        return ParsedCiOutcome {
            ci_string: String::new(),
            missing_ci_occupied: false,
        };
    }

    let ci_res = match ctx.cell {
        Data::Float(f) => Ci11::from_excel_numeric(*f),
        Data::Int(i) => Ci11::from_excel_numeric(*i as f64),
        _ => Ci11::parse(trimmed),
    };
    match ci_res {
        Ok(ci) => ParsedCiOutcome {
            ci_string: ci.into_inner(),
            missing_ci_occupied: false,
        },
        Err(e) => {
            let row_num = ctx.row_num;
            let worker_name = ctx.worker_name;
            let err_txt = format!("Fila {row_num}: CI inválido en '{worker_name}' ({e}).");
            row_errors.push(err_txt);
            audit_items.push(AuditItem {
                id: Uuid::new_v4().to_string(),
                month_id: ctx.month_id.to_string(),
                worker_id: Some(ctx.worker_id.to_string()),
                worker_name: ctx.worker_name.to_string(),
                ci: trimmed.to_string(),
                kind: "invalid_ci".to_string(),
                severity: AuditSeverity::Error,
                message: e.to_string(),
                field_key: Some("ci".to_string()),
                current_value: trimmed.to_string(),
                suggested_value: None,
                status: AuditStatus::Open,
                created_at: ctx.now.to_string(),
            });
            ParsedCiOutcome {
                ci_string: trimmed.to_string(),
                missing_ci_occupied: false,
            }
        }
    }
}

fn parse_sheet_rows_by_headers(
    month_id: &str,
    rows: &[Vec<Data>],
    start_row: usize,
    schema: &[SchemaColumn],
    header_map: &HashMap<String, usize>,
    detected_columns: Vec<ExcelDetectedColumn>,
    known_areas: &[String],
) -> ParsedSheetResult {
    let mut workers = Vec::new();
    let mut audit_items = Vec::new();
    let mut detected_separators = Vec::new();
    let mut row_errors = Vec::new();
    let mut separators_skipped = 0_usize;
    let mut current_estamento = "Sin clasificar".to_string();
    let mut current_vinculo = "Plantilla".to_string();
    let mut in_cuadro_section = false;
    let mut total_excel = MoneyCents::ZERO;
    let mut total_calc = MoneyCents::ZERO;
    let mut seen_slots: HashSet<(String, String)> = HashSet::new();
    let now = Utc::now().to_rfc3339();

    for (idx, row) in rows.iter().enumerate().skip(start_row) {
        let col_a = cell_at(header_map, row, "nombre")
            .map(cell_to_text)
            .unwrap_or_default();
        let col_b = cell_at(header_map, row, "categoria")
            .map(cell_to_text)
            .unwrap_or_default();
        let col_c = cell_at(header_map, row, "grupo")
            .map(cell_to_text)
            .unwrap_or_default();
        let col_d_cell = cell_at(header_map, row, "ci").unwrap_or(&Data::Empty);
        let col_d_text = cell_to_text(col_d_cell);
        let col_e = cell_at(header_map, row, "cargo")
            .map(cell_to_text)
            .unwrap_or_default();
        let col_f = cell_at(header_map, row, "sal_escala")
            .map(cell_to_text)
            .unwrap_or_default();

        if col_a.is_empty() && col_b.is_empty() && col_d_text.is_empty() && col_e.is_empty() {
            continue;
        }

        if let Some(sep) =
            classify_separator_with_areas(&col_a, &col_b, &col_d_text, &col_e, &col_f, known_areas)
        {
            separators_skipped += 1;
            match sep {
                SeparatorKind::Estamento(est) => {
                    current_estamento = est.clone();
                    current_vinculo = "Plantilla".to_string();
                    in_cuadro_section = false;
                    if !detected_separators.contains(&est) {
                        detected_separators.push(est);
                    }
                }
                SeparatorKind::CuadroSection => {
                    current_estamento = "Sin clasificar".to_string();
                    current_vinculo = "Plantilla".to_string();
                    in_cuadro_section = true;
                    let tag = "Cuadros (marcador)".to_string();
                    if !detected_separators.contains(&tag) {
                        detected_separators.push(tag);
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

        let explicit_occ = cell_at(header_map, row, "__plaza_ocupada")
            .and_then(|c| parse_bool_cell(c).ok().flatten());
        let vacant = is_vacant_row(explicit_occ, &col_a, &col_d_text, &col_e);
        let plaza_ocupada = !vacant;
        let worker_name = if col_a.trim().is_empty() && vacant {
            "Vacante".to_string()
        } else {
            col_a.clone()
        };

        let worker_id = Uuid::new_v4().to_string();
        let (grupo_norm, grupo_warn) = normalize_grupo(&col_c);
        if let Some(msg) = grupo_warn {
            audit_items.push(AuditItem {
                id: Uuid::new_v4().to_string(),
                month_id: month_id.to_string(),
                worker_id: Some(worker_id.clone()),
                worker_name: worker_name.clone(),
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

        let ci_outcome = parse_worker_ci_cell(
            &CiParseContext {
                cell: col_d_cell,
                raw_text: &col_d_text,
                vacant,
                row_num: idx + 1,
                worker_name: &worker_name,
                worker_id: &worker_id,
                month_id,
                now: &now,
            },
            &mut row_errors,
            &mut audit_items,
        );
        let ci_string = ci_outcome.ci_string;
        let _ = ci_outcome.missing_ci_occupied;

        let id_tarjeta = cell_at(header_map, row, "id_tarjeta")
            .and_then(|c| parse_integer_cell(c).ok().flatten())
            .filter(|&v| v > 0);

        let mut fields = BTreeMap::new();
        let mut row_calc = MoneyCents::ZERO;

        for col in schema {
            if is_base_field_key(&col.key) || col.field_type == FieldType::Calculated {
                continue;
            }
            let Some(&c_idx) = header_map.get(&col.key) else {
                continue;
            };
            let cell = row.get(c_idx).unwrap_or(&Data::Empty);
            match col.field_type {
                FieldType::Money => match parse_money_cell(cell) {
                    Ok(m) => {
                        fields.insert(col.key.clone(), serde_json::json!(m.0));
                        if col.sums_to_total {
                            row_calc = row_calc + m;
                        }
                    }
                    Err(err_msg) => {
                        let key = &col.key;
                        let row_num = idx + 1;
                        let msg = format!(
                            "Fila {row_num}: monto inválido en '{key}' ({err_msg}). Sin cero."
                        );
                        row_errors.push(msg.clone());
                        audit_items.push(AuditItem {
                            id: Uuid::new_v4().to_string(),
                            month_id: month_id.to_string(),
                            worker_id: Some(worker_id.clone()),
                            worker_name: worker_name.clone(),
                            ci: ci_string.clone(),
                            kind: "invalid_money".to_string(),
                            severity: AuditSeverity::Error,
                            message: msg,
                            field_key: Some(key.clone()),
                            current_value: cell_to_text(cell),
                            suggested_value: None,
                            status: AuditStatus::Open,
                            created_at: now.clone(),
                        });
                    }
                },
                FieldType::Integer => match parse_integer_cell(cell) {
                    Ok(Some(i)) => {
                        fields.insert(col.key.clone(), serde_json::json!(i));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        row_errors.push(format!("Fila {}: '{}' ({e}).", idx + 1, col.label));
                    }
                },
                FieldType::DecimalPercent => match parse_decimal_cell(cell) {
                    Ok(Some(f)) => {
                        fields.insert(col.key.clone(), serde_json::json!(f));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        row_errors.push(format!("Fila {}: '{}' ({e}).", idx + 1, col.label));
                    }
                },
                FieldType::Boolean => match parse_bool_cell(cell) {
                    Ok(Some(b)) => {
                        fields.insert(col.key.clone(), serde_json::json!(b));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        row_errors.push(format!("Fila {}: '{}' ({e}).", idx + 1, col.label));
                    }
                },
                FieldType::Date => match parse_date_cell(cell) {
                    Ok(Some(d)) => {
                        fields.insert(col.key.clone(), serde_json::json!(d));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        row_errors.push(format!("Fila {}: '{}' ({e}).", idx + 1, col.label));
                    }
                },
                FieldType::Ci11 => {
                    let raw_ci = match cell {
                        Data::Float(f) => Ci11::from_excel_numeric(*f)
                            .map(|c| c.into_inner())
                            .unwrap_or_else(|_| cell_to_text(cell)),
                        Data::Int(i) => Ci11::from_excel_numeric(*i as f64)
                            .map(|c| c.into_inner())
                            .unwrap_or_else(|_| cell_to_text(cell)),
                        _ => cell_to_text(cell),
                    };
                    if !raw_ci.is_empty() {
                        fields.insert(col.key.clone(), serde_json::json!(raw_ci));
                    }
                }
                FieldType::Text | FieldType::LongText | FieldType::Catalog => {
                    let txt = cell_to_text(cell);
                    if !txt.is_empty() {
                        fields.insert(col.key.clone(), serde_json::json!(txt));
                    }
                }
                FieldType::Calculated => {}
            }
        }

        let excel_total_cents = match cell_at(header_map, row, "total_calculado") {
            None | Some(Data::Empty) => None,
            Some(c) => match parse_money_cell(c) {
                Ok(v) => Some(v),
                Err(err_msg) => {
                    let row_num = idx + 1;
                    let msg = format!(
                        "Fila {row_num}: monto inválido en 'total_calculado' ({err_msg})."
                    );
                    row_errors.push(msg.clone());
                    audit_items.push(AuditItem {
                        id: Uuid::new_v4().to_string(),
                        month_id: month_id.to_string(),
                        worker_id: Some(worker_id.clone()),
                        worker_name: worker_name.clone(),
                        ci: ci_string.clone(),
                        kind: "invalid_money".to_string(),
                        severity: AuditSeverity::Error,
                        message: msg,
                        field_key: Some("total_calculado".to_string()),
                        current_value: cell_to_text(c),
                        suggested_value: None,
                        status: AuditStatus::Open,
                        created_at: now.clone(),
                    });
                    None
                }
            },
        };
        if let Some(et) = excel_total_cents {
            total_excel = total_excel + et;
            if et != row_calc {
                audit_items.push(AuditItem {
                    id: Uuid::new_v4().to_string(),
                    month_id: month_id.to_string(),
                    worker_id: Some(worker_id.clone()),
                    worker_name: worker_name.clone(),
                    ci: ci_string.clone(),
                    kind: "total_mismatch".to_string(),
                    severity: AuditSeverity::Error,
                    message: format!(
                        "Calculado ({}) difiere del total en Excel ({}).",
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
        let raw_estamento = cell_at(header_map, row, "estamento")
            .map(cell_to_text)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| current_estamento.clone());
        let legacy_cuadro_est = raw_estamento.eq_ignore_ascii_case("cuadros");
        let estamento = if legacy_cuadro_est {
            "Sin clasificar".to_string()
        } else {
            raw_estamento
        };

        let vinculo = cell_at(header_map, row, "vinculo")
            .map(cell_to_text)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| current_vinculo.clone());
        let plaza_raw = cell_at(header_map, row, "plaza")
            .map(cell_to_text)
            .filter(|s| !s.is_empty());
        let mut plaza = plaza_raw.unwrap_or_else(|| {
            if vinculo == "Pluriempleo" {
                "Pluriempleo".to_string()
            } else {
                "Plantilla".to_string()
            }
        });
        if !ci_string.trim().is_empty() && !seen_slots.insert((ci_string.clone(), plaza.clone())) {
            let prefix = if vinculo == "Pluriempleo" {
                "Pluriempleo"
            } else {
                row_errors.push(format!(
                    "Fila {}: CI '{ci_string}' duplicado en plaza '{plaza}' ({worker_name}).",
                    idx + 1
                ));
                "Duplicado"
            };
            let mut seq = 2_usize;
            loop {
                let cand = format!("{prefix} #{seq}");
                if seen_slots.insert((ci_string.clone(), cand.clone())) {
                    plaza = cand;
                    break;
                }
                seq += 1;
            }
        }

        let en_mision = cell_at(header_map, row, "__en_mision")
            .and_then(|c| parse_bool_cell(c).ok().flatten())
            .unwrap_or_else(|| {
                vinculo.to_lowercase().contains("misión") || col_e.to_lowercase().contains("misión")
            });
        let es_cuadro = cell_at(header_map, row, "es_cuadro")
            .and_then(|c| parse_bool_cell(c).ok().flatten())
            .unwrap_or(in_cuadro_section || legacy_cuadro_est || col_b.eq_ignore_ascii_case("C"));
        let certificado_medico = cell_at(header_map, row, "certificado_medico")
            .and_then(|c| parse_bool_cell(c).ok().flatten())
            .unwrap_or(false);
        let licencia_maternidad = cell_at(header_map, row, "licencia_maternidad")
            .and_then(|c| parse_bool_cell(c).ok().flatten())
            .unwrap_or(false);

        workers.push(WorkerRecord {
            id: worker_id,
            month_id: month_id.to_string(),
            row_order: idx as i64,
            id_tarjeta,
            estamento,
            nombre: worker_name,
            categoria: col_b,
            grupo: grupo_norm,
            ci: ci_string,
            plaza,
            cargo: col_e,
            vinculo,
            plaza_ocupada,
            en_mision,
            es_cuadro,
            certificado_medico,
            licencia_maternidad,
            excel_total_cents,
            fields,
            calculated_total_cents: row_calc,
            updated_at: now.clone(),
        });
    }

    ParsedSheetResult {
        workers,
        audit_items,
        detected_columns,
        separators_skipped,
        detected_separators,
        total_excel_cents: total_excel,
        total_calculated_cents: total_calc,
        row_errors,
    }
}

fn parse_sheet_rows_positional(
    month_id: &str,
    rows: &[Vec<Data>],
    overrides: &BTreeMap<String, String>,
    schema: &[SchemaColumn],
    detected_columns: Vec<ExcelDetectedColumn>,
    known_areas: &[String],
) -> ParsedSheetResult {
    let mut workers = Vec::new();
    let mut audit_items = Vec::new();
    let mut detected_separators = Vec::new();
    let mut row_errors = Vec::new();
    let mut separators_skipped = 0_usize;
    let mut current_estamento = "Sin clasificar".to_string();
    let mut current_vinculo = "Plantilla".to_string();
    let mut in_cuadro_section = false;
    let mut total_excel = MoneyCents::ZERO;
    let mut total_calc = MoneyCents::ZERO;
    let mut seen_slots: HashSet<(String, String)> = HashSet::new();
    let now = Utc::now().to_rfc3339();
    let start_row = detect_positional_start_row(rows);

    let idx_nombre = resolve_col_index("nombre", 0, overrides);
    let idx_cat = resolve_col_index("categoria", 1, overrides);
    let idx_grupo = resolve_col_index("grupo", 2, overrides);
    let idx_ci = resolve_col_index("ci", 3, overrides);
    let idx_cargo = resolve_col_index("cargo", 4, overrides);
    let idx_sal = resolve_col_index("sal_escala", 5, overrides);
    let idx_antig_anios = resolve_col_index("antig_anios", 6, overrides);
    let idx_total_z = resolve_col_index("total_calculado", 25, overrides);
    let opt_idx_card = overrides
        .get("id_tarjeta")
        .and_then(|s| excel_col_to_index(s));
    let opt_idx_cuadro = overrides
        .get("es_cuadro")
        .and_then(|s| excel_col_to_index(s));
    let opt_idx_estamento = overrides
        .get("estamento")
        .and_then(|s| excel_col_to_index(s));
    let opt_idx_vinculo = overrides
        .get("vinculo")
        .and_then(|s| excel_col_to_index(s));
    let opt_idx_plaza = overrides.get("plaza").and_then(|s| excel_col_to_index(s));
    let opt_idx_cert_med = overrides
        .get("certificado_medico")
        .and_then(|s| excel_col_to_index(s));
    let opt_idx_lic_mat = overrides
        .get("licencia_maternidad")
        .and_then(|s| excel_col_to_index(s));
    let opt_idx_plaza_occ = overrides
        .get("__plaza_ocupada")
        .and_then(|s| excel_col_to_index(s));
    let opt_idx_en_mision = overrides
        .get("__en_mision")
        .and_then(|s| excel_col_to_index(s));

    let money_map_keys: HashSet<&str> = MONEY_COLUMN_MAP.iter().map(|(_, k)| *k).collect();

    for (idx, row) in rows.iter().enumerate().skip(start_row) {
        let get = |c: usize| row.get(c).unwrap_or(&Data::Empty);
        let col_a = cell_to_text(get(idx_nombre));
        let col_b = cell_to_text(get(idx_cat));
        let col_c = cell_to_text(get(idx_grupo));
        let col_d_cell = get(idx_ci);
        let col_d_text = cell_to_text(col_d_cell);
        let col_e = cell_to_text(get(idx_cargo));
        let col_f = cell_to_text(get(idx_sal));

        if col_a.is_empty() && col_b.is_empty() && col_d_text.is_empty() && col_e.is_empty() {
            continue;
        }

        if let Some(sep) =
            classify_separator_with_areas(&col_a, &col_b, &col_d_text, &col_e, &col_f, known_areas)
        {
            separators_skipped += 1;
            match sep {
                SeparatorKind::Estamento(est) => {
                    current_estamento = est.clone();
                    current_vinculo = "Plantilla".to_string();
                    in_cuadro_section = false;
                    if !detected_separators.contains(&est) {
                        detected_separators.push(est);
                    }
                }
                SeparatorKind::CuadroSection => {
                    current_estamento = "Sin clasificar".to_string();
                    current_vinculo = "Plantilla".to_string();
                    in_cuadro_section = true;
                    let tag = "Cuadros (marcador)".to_string();
                    if !detected_separators.contains(&tag) {
                        detected_separators.push(tag);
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

        let explicit_occ = opt_idx_plaza_occ.and_then(|c| parse_bool_cell(get(c)).ok().flatten());
        let vacant = is_vacant_row(explicit_occ, &col_a, &col_d_text, &col_e);
        let plaza_ocupada = !vacant;
        let worker_name = if col_a.trim().is_empty() && vacant {
            "Vacante".to_string()
        } else {
            col_a.clone()
        };

        let worker_id = Uuid::new_v4().to_string();
        let (grupo_norm, grupo_warn) = normalize_grupo(&col_c);
        if let Some(msg) = grupo_warn {
            audit_items.push(AuditItem {
                id: Uuid::new_v4().to_string(),
                month_id: month_id.to_string(),
                worker_id: Some(worker_id.clone()),
                worker_name: worker_name.clone(),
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

        let ci_outcome = parse_worker_ci_cell(
            &CiParseContext {
                cell: col_d_cell,
                raw_text: &col_d_text,
                vacant,
                row_num: idx + 1,
                worker_name: &worker_name,
                worker_id: &worker_id,
                month_id,
                now: &now,
            },
            &mut row_errors,
            &mut audit_items,
        );
        let ci_string = ci_outcome.ci_string;
        let _ = ci_outcome.missing_ci_occupied;

        let id_tarjeta = opt_idx_card
            .and_then(|c| parse_integer_cell(get(c)).ok().flatten())
            .filter(|&v| v > 0);

        let mut fields = BTreeMap::new();
        let antig_anios = cell_to_text(get(idx_antig_anios));
        if !antig_anios.is_empty() {
            fields.insert("antig_anios".to_string(), serde_json::json!(antig_anios));
        }

        let mut row_calc = MoneyCents::ZERO;
        for &(default_idx, key) in MONEY_COLUMN_MAP {
            let c_idx = resolve_col_index(key, default_idx, overrides);
            match parse_money_cell(get(c_idx)) {
                Ok(m) => {
                    fields.insert(key.to_string(), serde_json::json!(m.0));
                    row_calc = row_calc + m;
                }
                Err(err_msg) => {
                    let row_num = idx + 1;
                    let msg = format!(
                        "Fila {row_num}: monto inválido en '{key}' ({err_msg}). Sin cero."
                    );
                    row_errors.push(msg.clone());
                    audit_items.push(AuditItem {
                        id: Uuid::new_v4().to_string(),
                        month_id: month_id.to_string(),
                        worker_id: Some(worker_id.clone()),
                        worker_name: worker_name.clone(),
                        ci: ci_string.clone(),
                        kind: "invalid_money".to_string(),
                        severity: AuditSeverity::Error,
                        message: msg,
                        field_key: Some(key.to_string()),
                        current_value: cell_to_text(get(c_idx)),
                        suggested_value: None,
                        status: AuditStatus::Open,
                        created_at: now.clone(),
                    });
                }
            }
        }

        for col in schema {
            if is_base_field_key(&col.key)
                || col.key == "antig_anios"
                || col.field_type == FieldType::Calculated
                || money_map_keys.contains(col.key.as_str())
            {
                continue;
            }
            let extra_idx = overrides
                .get(&col.key)
                .and_then(|s| excel_col_to_index(s))
                .or_else(|| {
                    col.excel_col
                        .as_deref()
                        .and_then(excel_col_to_index)
                        .filter(|&i| i >= 27)
                });
            let Some(c_idx) = extra_idx else {
                continue;
            };
            let cell = get(c_idx);
            match col.field_type {
                FieldType::Money => match parse_money_cell(cell) {
                    Ok(m) => {
                        fields.insert(col.key.clone(), serde_json::json!(m.0));
                        if col.sums_to_total {
                            row_calc = row_calc + m;
                        }
                    }
                    Err(err_msg) => {
                        let key = &col.key;
                        let row_num = idx + 1;
                        let msg = format!(
                            "Fila {row_num}: monto inválido en '{key}' ({err_msg}). Sin cero."
                        );
                        row_errors.push(msg.clone());
                        audit_items.push(AuditItem {
                            id: Uuid::new_v4().to_string(),
                            month_id: month_id.to_string(),
                            worker_id: Some(worker_id.clone()),
                            worker_name: worker_name.clone(),
                            ci: ci_string.clone(),
                            kind: "invalid_money".to_string(),
                            severity: AuditSeverity::Error,
                            message: msg,
                            field_key: Some(key.clone()),
                            current_value: cell_to_text(cell),
                            suggested_value: None,
                            status: AuditStatus::Open,
                            created_at: now.clone(),
                        });
                    }
                },
                FieldType::Integer => match parse_integer_cell(cell) {
                    Ok(Some(i)) => {
                        fields.insert(col.key.clone(), serde_json::json!(i));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        row_errors.push(format!("Fila {}: '{}' ({e}).", idx + 1, col.label));
                    }
                },
                FieldType::DecimalPercent => match parse_decimal_cell(cell) {
                    Ok(Some(f)) => {
                        fields.insert(col.key.clone(), serde_json::json!(f));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        row_errors.push(format!("Fila {}: '{}' ({e}).", idx + 1, col.label));
                    }
                },
                FieldType::Boolean => match parse_bool_cell(cell) {
                    Ok(Some(b)) => {
                        fields.insert(col.key.clone(), serde_json::json!(b));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        row_errors.push(format!("Fila {}: '{}' ({e}).", idx + 1, col.label));
                    }
                },
                FieldType::Date => match parse_date_cell(cell) {
                    Ok(Some(d)) => {
                        fields.insert(col.key.clone(), serde_json::json!(d));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        row_errors.push(format!("Fila {}: '{}' ({e}).", idx + 1, col.label));
                    }
                },
                FieldType::Ci11 => {
                    let raw_ci = match cell {
                        Data::Float(f) => Ci11::from_excel_numeric(*f)
                            .map(|c| c.into_inner())
                            .unwrap_or_else(|_| cell_to_text(cell)),
                        Data::Int(i) => Ci11::from_excel_numeric(*i as f64)
                            .map(|c| c.into_inner())
                            .unwrap_or_else(|_| cell_to_text(cell)),
                        _ => cell_to_text(cell),
                    };
                    if !raw_ci.is_empty() {
                        fields.insert(col.key.clone(), serde_json::json!(raw_ci));
                    }
                }
                FieldType::Text | FieldType::LongText | FieldType::Catalog => {
                    let txt = cell_to_text(cell);
                    if !txt.is_empty() {
                        fields.insert(col.key.clone(), serde_json::json!(txt));
                    }
                }
                FieldType::Calculated => {}
            }
        }

        let excel_total_cents = match get(idx_total_z) {
            Data::Empty => None,
            cell => match parse_money_cell(cell) {
                Ok(v) => Some(v),
                Err(err_msg) => {
                    let row_num = idx + 1;
                    let msg = format!(
                        "Fila {row_num}: monto inválido en 'total_calculado' ({err_msg})."
                    );
                    row_errors.push(msg.clone());
                    audit_items.push(AuditItem {
                        id: Uuid::new_v4().to_string(),
                        month_id: month_id.to_string(),
                        worker_id: Some(worker_id.clone()),
                        worker_name: worker_name.clone(),
                        ci: ci_string.clone(),
                        kind: "invalid_money".to_string(),
                        severity: AuditSeverity::Error,
                        message: msg,
                        field_key: Some("total_calculado".to_string()),
                        current_value: cell_to_text(cell),
                        suggested_value: None,
                        status: AuditStatus::Open,
                        created_at: now.clone(),
                    });
                    None
                }
            },
        };
        if let Some(et) = excel_total_cents {
            total_excel = total_excel + et;
            if et != row_calc {
                audit_items.push(AuditItem {
                    id: Uuid::new_v4().to_string(),
                    month_id: month_id.to_string(),
                    worker_id: Some(worker_id.clone()),
                    worker_name: worker_name.clone(),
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
        let raw_estamento = opt_idx_estamento
            .map(|c| cell_to_text(get(c)))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| current_estamento.clone());
        let legacy_cuadro_est = raw_estamento.eq_ignore_ascii_case("cuadros");
        let estamento = if legacy_cuadro_est {
            "Sin clasificar".to_string()
        } else {
            raw_estamento
        };

        let vinculo = opt_idx_vinculo
            .map(|c| cell_to_text(get(c)))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| current_vinculo.clone());

        let is_mision = opt_idx_en_mision
            .and_then(|c| parse_bool_cell(get(c)).ok().flatten())
            .unwrap_or_else(|| {
                vinculo.to_lowercase().contains("misión") || col_e.to_lowercase().contains("misión")
            });
        let es_cuadro = opt_idx_cuadro
            .and_then(|c| parse_bool_cell(get(c)).ok().flatten())
            .unwrap_or(in_cuadro_section || legacy_cuadro_est || col_b.eq_ignore_ascii_case("C"));
        let certificado_medico = opt_idx_cert_med
            .and_then(|c| parse_bool_cell(get(c)).ok().flatten())
            .unwrap_or(false);
        let licencia_maternidad = opt_idx_lic_mat
            .and_then(|c| parse_bool_cell(get(c)).ok().flatten())
            .unwrap_or(false);

        let mut plaza = opt_idx_plaza
            .map(|c| cell_to_text(get(c)))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if vinculo == "Pluriempleo" {
                    "Pluriempleo".to_string()
                } else {
                    "Plantilla".to_string()
                }
            });

        if !ci_string.trim().is_empty() && !seen_slots.insert((ci_string.clone(), plaza.clone())) {
            if vinculo == "Pluriempleo" {
                let mut seq = 2_usize;
                loop {
                    let cand = format!("Pluriempleo #{seq}");
                    if seen_slots.insert((ci_string.clone(), cand.clone())) {
                        plaza = cand;
                        break;
                    }
                    seq += 1;
                }
            } else {
                row_errors.push(format!(
                    "Fila {}: CI '{ci_string}' duplicado en plaza '{plaza}' ({worker_name}).",
                    idx + 1
                ));
                let mut seq = 2_usize;
                loop {
                    let cand = format!("Duplicado #{seq}");
                    if seen_slots.insert((ci_string.clone(), cand.clone())) {
                        plaza = cand;
                        break;
                    }
                    seq += 1;
                }
            }
        }

        workers.push(WorkerRecord {
            id: worker_id,
            month_id: month_id.to_string(),
            row_order: idx as i64,
            id_tarjeta,
            estamento,
            nombre: worker_name,
            categoria: col_b,
            grupo: grupo_norm,
            ci: ci_string,
            plaza,
            cargo: col_e,
            vinculo,
            plaza_ocupada,
            en_mision: is_mision,
            es_cuadro,
            certificado_medico,
            licencia_maternidad,
            excel_total_cents,
            fields,
            calculated_total_cents: row_calc,
            updated_at: now.clone(),
        });
    }

    ParsedSheetResult {
        workers,
        audit_items,
        detected_columns,
        separators_skipped,
        detected_separators,
        total_excel_cents: total_excel,
        total_calculated_cents: total_calc,
        row_errors,
    }
}

pub fn import_sheets_from_xlsx(
    conn: &mut Connection,
    db_path: &Path,
    actor: &UserAccount,
    excel_path: &Path,
    mappings: Vec<ImportSheetMapping>,
) -> RhResult<Vec<ImportSummary>> {
    let any_replace = mappings.iter().any(|m| m.selected && m.replace_existing);
    let options = ImportExecutionOptions {
        import_month: true,
        import_catalogs: false,
        import_scales: false,
        import_schema: false,
        strategy: if any_replace {
            "replace".to_string()
        } else {
            "merge".to_string()
        },
        legacy_cuadro_area: None,
        expected_file_sha256: None,
    };
    import_workbook_with_options(conn, db_path, actor, excel_path, mappings, options)
}

fn upsert_catalog_entries_from_workers(
    tx: &Connection,
    workers: &[WorkerRecord],
) -> RhResult<usize> {
    let mut added = 0_usize;
    let max_ord: i64 = tx.query_row(
        "SELECT COALESCE(MAX(sort_order), 100) FROM catalogs",
        [],
        |r| r.get(0),
    )?;
    let mut next_ord = max_ord + 10;

    let mut pairs: BTreeSet<(&str, String, String)> = BTreeSet::new();
    for w in workers {
        let area = w.estamento.trim();
        if !area.is_empty() && area != "Sin clasificar" && !area.eq_ignore_ascii_case("cuadros") {
            let code = area.chars().take(4).collect::<String>().to_uppercase();
            pairs.insert(("estamentos", code, area.to_string()));
        }
        let cargo = w.cargo.trim();
        if !cargo.is_empty() {
            let code = cargo.chars().take(4).collect::<String>().to_uppercase();
            pairs.insert(("cargos", code, cargo.to_string()));
        }
        let grupo = w.grupo.trim();
        if !grupo.is_empty() {
            pairs.insert(("grupos", grupo.to_string(), grupo.to_string()));
        }
        let cat = w.categoria.trim();
        if !cat.is_empty() {
            pairs.insert(("categorias", cat.to_string(), cat.to_string()));
        }
    }

    for (cat_key, code, label) in pairs {
        let exists: i64 = tx.query_row(
            "SELECT COUNT(*) FROM catalogs WHERE catalog_key = ?1 AND lower(label) = lower(?2)",
            params![cat_key, label],
            |r| r.get(0),
        )?;
        if exists == 0 {
            let id = format!("cat-{}", Uuid::new_v4());
            tx.execute(
                "INSERT OR IGNORE INTO catalogs (id, catalog_key, code, label, sort_order, active)
                 VALUES (?1, ?2, ?3, ?4, ?5, 1)",
                params![id, cat_key, code, label, next_ord],
            )?;
            next_ord += 10;
            added += 1;
        }
    }
    Ok(added)
}

fn upsert_scales_from_workers(
    tx: &Connection,
    workers: &[WorkerRecord],
    replace_existing: bool,
) -> RhResult<usize> {
    let mut freq_by_group: BTreeMap<String, BTreeMap<i64, usize>> = BTreeMap::new();
    for w in workers {
        let g = w.grupo.trim().to_uppercase();
        if g.is_empty() {
            continue;
        }
        let sal = w
            .fields
            .get("sal_escala")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if sal <= 0 {
            continue;
        }
        *freq_by_group.entry(g).or_default().entry(sal).or_insert(0) += 1;
    }

    let mut ord: i64 = tx.query_row(
        "SELECT COALESCE(MAX(sort_order), 100) FROM salary_scales",
        [],
        |r| r.get(0),
    )?;
    let mut changed = 0_usize;
    for (grupo, freq_map) in freq_by_group {
        let Some(cents) = freq_map
            .iter()
            .max_by_key(|(&val, &cnt)| (cnt, val))
            .map(|(&val, _)| val)
        else {
            continue;
        };
        let current: Option<i64> = tx
            .query_row(
                "SELECT salario_escala_cents FROM salary_scales WHERE grupo = ?1",
                params![grupo],
                |r| r.get(0),
            )
            .ok();
        match current {
            None => {
                ord += 10;
                tx.execute(
                    "INSERT INTO salary_scales (
                        grupo, salario_escala_cents, description, sort_order, effective_from
                     ) VALUES (?1, ?2, 'Detectado en Excel', ?3, NULL)",
                    params![grupo, cents, ord],
                )?;
                changed += 1;
            }
            Some(prev) if replace_existing && prev != cents => {
                tx.execute(
                    "UPDATE salary_scales SET salario_escala_cents = ?1 WHERE grupo = ?2",
                    params![cents, grupo],
                )?;
                changed += 1;
            }
            _ => {}
        }
    }
    Ok(changed)
}

fn field_type_to_str(ft: FieldType) -> &'static str {
    match ft {
        FieldType::Money => "money",
        FieldType::Text => "text",
        FieldType::Integer => "integer",
        FieldType::Ci11 => "ci11",
        FieldType::Catalog => "catalog",
        FieldType::Boolean => "boolean",
        FieldType::Date => "date",
        FieldType::DecimalPercent => "decimal_percent",
        FieldType::LongText => "long_text",
        FieldType::Calculated => "calculated",
    }
}

fn upsert_schema_from_detected_columns(
    tx: &Connection,
    detected_cols: &[ExcelDetectedColumn],
) -> RhResult<usize> {
    let mut added = 0_usize;
    let max_ord: i64 = tx.query_row(
        "SELECT COALESCE(MAX(sort_order), 260) FROM schema_columns",
        [],
        |r| r.get(0),
    )?;
    let mut next_ord = max_ord + 10;

    for col in detected_cols {
        if col.mapped_key.is_some() || col.index == 26 || col.letter.eq_ignore_ascii_case("AA") {
            continue;
        }
        let header = col.header_text.trim();
        if header.is_empty() {
            continue;
        }
        let slug: String = normalize_separator_text(header)
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let clean_slug = slug.trim_matches('_').to_string();
        if clean_slug.is_empty() {
            continue;
        }
        let key = format!("imp_{clean_slug}");
        let exists: i64 = tx.query_row(
            "SELECT COUNT(*) FROM schema_columns WHERE key = ?1 OR lower(label) = lower(?2)",
            params![key, header],
            |r| r.get(0),
        )?;
        if exists == 0 {
            let ft_str = field_type_to_str(col.inferred_type.unwrap_or(FieldType::Text));
            tx.execute(
                "INSERT OR IGNORE INTO schema_columns (
                    key, label, field_type, note, sort_order, visible, sums_to_total,
                    excel_col, required, unique_in_month, catalog_key, width,
                    exportable, locked_base
                ) VALUES (
                    ?1, ?2, ?3, 'Importado desde Excel', ?4, 1, 0, ?5, 0, 0, NULL, 120, 1, 0
                )",
                params![key, header, ft_str, next_ord, col.letter],
            )?;
            next_ord += 10;
            added += 1;
        }
    }
    Ok(added)
}

fn assign_missing_card_ids_for_import(
    conn: &Connection,
    period: &str,
    workers: &mut [WorkerRecord],
) -> RhResult<()> {
    let year_str = period.get(0..4).unwrap_or("2025");
    let year_like = format!("{year_str}-%");

    let mut existing_by_slot: HashMap<(String, String), i64> = HashMap::new();
    let mut used_ids: HashSet<i64> = HashSet::new();
    let mut stmt = conn.prepare(
        "SELECT w.ci, w.plaza, w.id_tarjeta
         FROM workers w
         INNER JOIN months m ON m.month_id = w.month_id
         WHERE m.period LIKE ?1 AND w.id_tarjeta IS NOT NULL",
    )?;
    for row in stmt.query_map(params![year_like], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })? {
        let (ci, plaza, cid) = row?;
        used_ids.insert(cid);
        if !ci.trim().is_empty() {
            existing_by_slot.insert((ci, plaza), cid);
        }
    }
    drop(stmt);

    for w in workers.iter() {
        if let Some(cid) = w.id_tarjeta {
            used_ids.insert(cid);
        }
    }

    let mut next_id = used_ids.iter().copied().max().unwrap_or(0) + 1;
    for w in workers.iter_mut() {
        if !w.plaza_ocupada || w.id_tarjeta.is_some() {
            continue;
        }
        if !w.ci.trim().is_empty() {
            if let Some(&cid) = existing_by_slot.get(&(w.ci.clone(), w.plaza.clone())) {
                w.id_tarjeta = Some(cid);
                continue;
            }
        }
        while used_ids.contains(&next_id) {
            next_id += 1;
        }
        w.id_tarjeta = Some(next_id);
        used_ids.insert(next_id);
        if !w.ci.trim().is_empty() {
            existing_by_slot.insert((w.ci.clone(), w.plaza.clone()), next_id);
        }
        next_id += 1;
    }

    Ok(())
}

/// Importación modular y selectiva desde Excel (Mes, Catálogos, Escalas, Esquema)
/// con estrategia Fusionar (`merge`) o Reemplazar (`replace`) tras respaldo SHA-256 verificado.
pub fn import_workbook_with_options(
    conn: &mut Connection,
    db_path: &Path,
    actor: &UserAccount,
    excel_path: &Path,
    mappings: Vec<ImportSheetMapping>,
    options: ImportExecutionOptions,
) -> RhResult<Vec<ImportSummary>> {
    require_admin(actor)?;
    if !options.import_month
        && !options.import_catalogs
        && !options.import_scales
        && !options.import_schema
    {
        let msg = "Seleccione al menos un bloque a importar (Mes, Catálogos, Escalas o Esquema).";
        return Err(RhError::Validation(msg.into()));
    }

    let selected: Vec<ImportSheetMapping> = mappings.into_iter().filter(|m| m.selected).collect();
    if selected.is_empty() {
        let msg = "Seleccione al menos una hoja del libro Excel para importar.";
        return Err(RhError::Validation(msg.into()));
    }

    for map in &selected {
        validate_column_overrides(&map.column_overrides)?;
    }

    let file_bytes = std::fs::read(excel_path)?;
    let actual_sha256 = sha256_hex(&file_bytes);
    if let Some(ref expected) = options.expected_file_sha256 {
        let trimmed = expected.trim();
        if !trimmed.is_empty() && trimmed != actual_sha256 {
            let msg = "El archivo Excel cambió desde el último análisis. \
                       Re-analiza el libro antes de confirmar.";
            return Err(RhError::Conflict(msg.into()));
        }
    }

    let is_replace = options.strategy == "replace";

    if options.import_month {
        for map in &selected {
            validate_period(&map.target_period)?;
            let existing: Option<(String, i64)> = conn
                .query_row(
                    "SELECT label, closed FROM months WHERE period = ?1",
                    params![map.target_period],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .ok();
            if let Some((lbl, closed)) = existing {
                if closed != 0 {
                    let msg = format!("{lbl} ({})", map.target_period);
                    return Err(RhError::MonthClosed(msg));
                }
                if is_replace && !map.replace_existing {
                    let p = &map.target_period;
                    let msg = format!(
                        "Periodo {p} ya existe. Activa 'Reemplazar tras respaldo' o usa estrategia Fusionar."
                    );
                    return Err(RhError::Conflict(msg));
                }
            }
        }
    }

    let backup = create_verified_backup(conn, db_path)?;
    let mut schema = get_schema(conn)?;
    let mut known_area_labels: Vec<String> = get_catalogs(conn)?
        .into_iter()
        .filter(|c| c.catalog_key == "estamentos")
        .map(|c| c.label)
        .collect();

    let tx = conn.transaction()?;
    let mut summaries = Vec::new();
    let mut audit_logs: Vec<String> = Vec::new();

    for map in selected {
        let mut schema_added = 0_usize;
        if options.import_schema {
            let initial_parse = read_sheet_for_import_with_areas(
                excel_path,
                &map.sheet_name,
                "schema-scan",
                &map.column_overrides,
                &schema,
                &known_area_labels,
            )?;
            schema_added =
                upsert_schema_from_detected_columns(&tx, &initial_parse.detected_columns)?;
            if schema_added > 0 {
                schema = get_schema(&tx)?;
            }
        }

        let existing_month_id: Option<String> = if options.import_month {
            tx.query_row(
                "SELECT month_id FROM months WHERE period = ?1",
                params![map.target_period],
                |r| r.get(0),
            )
            .ok()
        } else {
            None
        };

        let target_month_id = if options.import_month && !is_replace {
            existing_month_id
                .clone()
                .unwrap_or_else(|| format!("m-{}", Uuid::new_v4()))
        } else {
            format!("m-{}", Uuid::new_v4())
        };

        let mut parsed = read_sheet_for_import_with_areas(
            excel_path,
            &map.sheet_name,
            &target_month_id,
            &map.column_overrides,
            &schema,
            &known_area_labels,
        )?;

        if let Some(area) = options
            .legacy_cuadro_area
            .as_ref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            for w in &mut parsed.workers {
                if w.es_cuadro && w.estamento == "Sin clasificar" {
                    w.estamento = area.to_string();
                }
            }
        }

        if options.import_month {
            assign_missing_card_ids_for_import(&tx, &map.target_period, &mut parsed.workers)?;
        }

        let mut catalogs_added = 0_usize;
        let mut scales_updated = 0_usize;
        if options.import_catalogs {
            catalogs_added = upsert_catalog_entries_from_workers(&tx, &parsed.workers)?;
            if catalogs_added > 0 {
                known_area_labels = get_catalogs(&tx)?
                    .into_iter()
                    .filter(|c| c.catalog_key == "estamentos")
                    .map(|c| c.label)
                    .collect();
            }
        }
        if options.import_scales {
            scales_updated = upsert_scales_from_workers(&tx, &parsed.workers, is_replace)?;
        }

        let catalogs = get_catalogs(&tx)?;
        let now = Utc::now().to_rfc3339();
        let mut imported_workers = 0_usize;
        let mut audit_count = 0_usize;

        if options.import_month {
            let mut combined_audit = parsed.audit_items;
            let extra_audit = audit_month_workers(&target_month_id, &parsed.workers);
            for item in extra_audit {
                if item.kind == "duplicate_ci" || item.kind == "duplicate_card_id" {
                    combined_audit.push(item);
                }
            }
            let cat_audit =
                find_unknown_catalog_items(&target_month_id, &parsed.workers, &catalogs);
            combined_audit.extend(cat_audit);

            if is_replace {
                tx.execute(
                    "DELETE FROM months WHERE period = ?1",
                    params![map.target_period],
                )?;
                tx.execute(
                    "INSERT INTO months (
                        month_id, period, label, closed, source_note, created_at, updated_at
                     ) VALUES (?1, ?2, ?3, 0, ?4, ?5, ?5)",
                    params![
                        target_month_id,
                        map.target_period,
                        map.sheet_name,
                        format!("Importado desde Excel ({})", map.sheet_name),
                        now
                    ],
                )?;
                for w in &parsed.workers {
                    insert_worker_row(&tx, &target_month_id, w, &now)?;
                    imported_workers += 1;
                }
                audit_count = combined_audit.len();
                save_audit_items(&tx, &combined_audit)?;
            } else if let Some(ref existing_mid) = existing_month_id {
                tx.execute(
                    "UPDATE months SET updated_at = ?1, source_note = ?2 WHERE month_id = ?3",
                    params![
                        now,
                        format!("Fusionado desde Excel ({})", map.sheet_name),
                        existing_mid
                    ],
                )?;

                let mut preserved_keys: HashSet<(Option<String>, String, Option<String>)> =
                    HashSet::new();
                {
                    let mut p_stmt = tx.prepare(
                        "SELECT worker_id, kind, field_key
                         FROM audit_items
                         WHERE month_id = ?1 AND status IN ('applied', 'ignored')",
                    )?;
                    for row in p_stmt.query_map(params![existing_mid], |r| {
                        Ok((
                            r.get::<_, Option<String>>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, Option<String>>(2)?,
                        ))
                    })? {
                        preserved_keys.insert(row?);
                    }
                }
                tx.execute(
                    "DELETE FROM audit_items WHERE month_id = ?1 AND status = 'open'",
                    params![existing_mid],
                )?;

                let mut vacant_queues: HashMap<(String, String, String), VecDeque<String>> =
                    HashMap::new();
                let mut occ_no_ci_queues: HashMap<
                    (String, String, String, String),
                    VecDeque<(String, Option<i64>)>,
                > = HashMap::new();
                {
                    let mut v_stmt = tx.prepare(
                        "SELECT id, nombre, estamento, cargo, plaza, plaza_ocupada, id_tarjeta
                         FROM workers
                         WHERE month_id = ?1 AND trim(ci) = ''
                         ORDER BY row_order ASC",
                    )?;
                    for row in v_stmt.query_map(params![existing_mid], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, String>(4)?,
                            r.get::<_, i64>(5)? != 0,
                            r.get::<_, Option<i64>>(6)?,
                        ))
                    })? {
                        let (id, nombre, est, cargo, plaza, occ, cid) = row?;
                        if !occ {
                            vacant_queues
                                .entry((est, cargo, plaza))
                                .or_default()
                                .push_back(id);
                        } else {
                            occ_no_ci_queues
                                .entry((nombre, est, cargo, plaza))
                                .or_default()
                                .push_back((id, cid));
                        }
                    }
                }

                let mut id_remap: HashMap<String, String> = HashMap::new();
                for w in &parsed.workers {
                    if !w.ci.trim().is_empty() {
                        let match_id: Option<String> = tx
                            .query_row(
                                "SELECT id FROM workers
                                 WHERE month_id = ?1 AND ci = ?2 AND plaza = ?3",
                                params![existing_mid, w.ci, w.plaza],
                                |r| r.get(0),
                            )
                            .ok();
                        if let Some(eid) = match_id {
                            id_remap.insert(w.id.clone(), eid.clone());
                            let mut updated_w = w.clone();
                            updated_w.id = eid;
                            insert_worker_row(&tx, existing_mid, &updated_w, &now)?;
                        } else {
                            insert_worker_row(&tx, existing_mid, w, &now)?;
                        }
                    } else if !w.plaza_ocupada {
                        let matched_vac = vacant_queues
                            .get_mut(&(w.estamento.clone(), w.cargo.clone(), w.plaza.clone()))
                            .and_then(|q| q.pop_front());
                        if let Some(eid) = matched_vac {
                            id_remap.insert(w.id.clone(), eid.clone());
                            let mut updated_w = w.clone();
                            updated_w.id = eid;
                            insert_worker_row(&tx, existing_mid, &updated_w, &now)?;
                        } else {
                            insert_worker_row(&tx, existing_mid, w, &now)?;
                        }
                    } else {
                        let matched_occ = occ_no_ci_queues
                            .get_mut(&(
                                w.nombre.clone(),
                                w.estamento.clone(),
                                w.cargo.clone(),
                                w.plaza.clone(),
                            ))
                            .and_then(|q| q.pop_front());
                        if let Some((eid, prev_cid)) = matched_occ {
                            id_remap.insert(w.id.clone(), eid.clone());
                            let mut updated_w = w.clone();
                            updated_w.id = eid;
                            if let Some(pcid) = prev_cid {
                                updated_w.id_tarjeta = Some(pcid);
                            }
                            insert_worker_row(&tx, existing_mid, &updated_w, &now)?;
                        } else {
                            insert_worker_row(&tx, existing_mid, w, &now)?;
                        }
                    }
                    imported_workers += 1;
                }

                let mut filtered_audit = Vec::new();
                for mut item in combined_audit {
                    if let Some(ref wid) = item.worker_id {
                        if let Some(mapped_id) = id_remap.get(wid) {
                            item.worker_id = Some(mapped_id.clone());
                        }
                    }
                    let key = (
                        item.worker_id.clone(),
                        item.kind.clone(),
                        item.field_key.clone(),
                    );
                    if !preserved_keys.contains(&key) {
                        filtered_audit.push(item);
                    }
                }
                audit_count = filtered_audit.len();
                save_audit_items(&tx, &filtered_audit)?;
            } else {
                tx.execute(
                    "INSERT INTO months (
                        month_id, period, label, closed, source_note, created_at, updated_at
                     ) VALUES (?1, ?2, ?3, 0, ?4, ?5, ?5)",
                    params![
                        target_month_id,
                        map.target_period,
                        map.sheet_name,
                        format!("Importado desde Excel ({})", map.sheet_name),
                        now
                    ],
                )?;
                for w in &parsed.workers {
                    insert_worker_row(&tx, &target_month_id, w, &now)?;
                    imported_workers += 1;
                }
                audit_count = combined_audit.len();
                save_audit_items(&tx, &combined_audit)?;
            }
        }

        let detail = format!(
            "Excel '{}' → {} (mes: {}, catálogos: +{}, escalas: {}, esquema: +{})",
            map.sheet_name,
            map.target_period,
            imported_workers,
            catalogs_added,
            scales_updated,
            schema_added
        );
        audit_logs.push(detail);

        summaries.push(ImportSummary {
            month_id: target_month_id,
            period: map.target_period,
            imported_workers,
            catalogs_added,
            scales_updated,
            schema_added,
            separators_skipped: parsed.separators_skipped,
            audit_items_created: audit_count,
            backup_path: Some(backup.path.clone()),
            row_errors: parsed.row_errors,
        });
    }

    tx.commit()?;
    for detail in audit_logs {
        record_auth_audit(
            conn,
            "excel_import",
            &actor.username,
            Some(&actor.id),
            true,
            &detail,
        )?;
    }

    Ok(summaries)
}

fn insert_worker_row(tx: &Connection, month_id: &str, w: &WorkerRecord, now: &str) -> RhResult<()> {
    tx.execute(
        "INSERT INTO workers (
            id, month_id, row_order, id_tarjeta, estamento, nombre, categoria, grupo, ci,
            plaza, cargo, vinculo, plaza_ocupada, en_mision, es_cuadro,
            certificado_medico, licencia_maternidad, excel_total_cents, fields_json,
            calculated_total_cents, updated_at
        ) VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10,
            ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21
        )
        ON CONFLICT(id) DO UPDATE SET
            row_order = excluded.row_order,
            id_tarjeta = excluded.id_tarjeta,
            estamento = excluded.estamento,
            nombre = excluded.nombre,
            categoria = excluded.categoria,
            grupo = excluded.grupo,
            ci = excluded.ci,
            plaza = excluded.plaza,
            cargo = excluded.cargo,
            vinculo = excluded.vinculo,
            plaza_ocupada = excluded.plaza_ocupada,
            en_mision = excluded.en_mision,
            es_cuadro = excluded.es_cuadro,
            certificado_medico = excluded.certificado_medico,
            licencia_maternidad = excluded.licencia_maternidad,
            excel_total_cents = excluded.excel_total_cents,
            fields_json = excluded.fields_json,
            calculated_total_cents = excluded.calculated_total_cents,
            updated_at = excluded.updated_at",
        params![
            w.id,
            month_id,
            w.row_order,
            w.id_tarjeta,
            w.estamento,
            w.nombre,
            w.categoria,
            w.grupo,
            w.ci,
            w.plaza,
            w.cargo,
            w.vinculo,
            w.plaza_ocupada as i64,
            w.en_mision as i64,
            w.es_cuadro as i64,
            w.certificado_medico as i64,
            w.licencia_maternidad as i64,
            w.excel_total_cents.map(|m| m.0),
            serde_json::to_string(&w.fields)?,
            w.calculated_total_cents.0,
            now
        ],
    )?;
    Ok(())
}

pub fn export_workbook_from_db(
    conn: &Connection,
    actor: &UserAccount,
    output_path: &Path,
    scope: ExportScope,
) -> RhResult<usize> {
    require_can_export(actor)?;
    let schema: Vec<SchemaColumn> = get_schema(conn)?
        .into_iter()
        .filter(|c| c.exportable)
        .collect();
    let all_months = list_months(conn)?;

    let selected_months: Vec<MonthRecord> = match &scope {
        ExportScope::CleanTemplate => Vec::new(),
        ExportScope::SingleMonth { month_id } => all_months
            .into_iter()
            .filter(|m| &m.month_id == month_id)
            .collect(),
        ExportScope::Range {
            from_period,
            to_period,
        } => {
            validate_period(from_period)?;
            validate_period(to_period)?;
            if from_period > to_period {
                let msg = "El periodo inicial del rango no puede ser posterior al final.";
                return Err(RhError::Validation(msg.into()));
            }
            all_months
                .into_iter()
                .filter(|m| {
                    m.period.as_str() >= from_period.as_str()
                        && m.period.as_str() <= to_period.as_str()
                })
                .rev()
                .collect()
        }
        ExportScope::FullYear { year } => {
            let prefix = format!("{year}-");
            all_months
                .into_iter()
                .filter(|m| m.period.starts_with(&prefix))
                .rev()
                .collect()
        }
    };

    if !matches!(scope, ExportScope::CleanTemplate) && selected_months.is_empty() {
        let msg = "No existen meses en SQLite para el alcance de exportación.";
        return Err(RhError::NotFound(msg.into()));
    }

    let mut sheets: Vec<(MonthRecord, Vec<WorkerRecord>)> = Vec::new();
    let mut exported_count = 0_usize;

    if matches!(scope, ExportScope::CleanTemplate) {
        sheets.push((
            MonthRecord {
                month_id: "template".to_string(),
                period: "AAAA-MM".to_string(),
                label: "Plantilla Limpia".to_string(),
                closed: false,
                source_note: "Plantilla sin trabajadores".to_string(),
                created_at: String::new(),
                updated_at: String::new(),
            },
            Vec::new(),
        ));
    } else {
        for m in selected_months {
            let mut workers = load_month_workers(conn, &m.month_id)?;
            workers.sort_by(|a, b| {
                a.estamento
                    .cmp(&b.estamento)
                    .then_with(|| a.row_order.cmp(&b.row_order))
                    .then_with(|| a.nombre.cmp(&b.nombre))
            });
            exported_count += workers.len();
            sheets.push((m, workers));
        }
    }

    export_months_with_schema_to_xlsx(output_path, &sheets, &schema)?;
    let _ = record_auth_audit(
        conn,
        "excel_export",
        &actor.username,
        Some(&actor.id),
        true,
        &format!(
            "Exportado libro '{}' ({exported_count} registros).",
            output_path.display()
        ),
    );
    Ok(exported_count)
}

fn build_horizontal_sum_formula(row_1based: u32, sum_cols: &[u16]) -> Option<String> {
    if sum_cols.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    let mut i = 0_usize;
    while i < sum_cols.len() {
        let start = sum_cols[i];
        let mut end = start;
        while i + 1 < sum_cols.len() && sum_cols[i + 1] == end + 1 {
            i += 1;
            end = sum_cols[i];
        }
        let start_col = index_to_excel_col(start as usize);
        if start == end {
            parts.push(format!("{start_col}{row_1based}"));
        } else {
            let end_col = index_to_excel_col(end as usize);
            parts.push(format!("{start_col}{row_1based}:{end_col}{row_1based}"));
        }
        i += 1;
    }
    Some(format!("=SUM({})", parts.join(",")))
}

fn build_vertical_sum_formula(col_idx: u16, rows_1based: &[u32]) -> Option<String> {
    if rows_1based.is_empty() {
        return None;
    }
    let col_letter = index_to_excel_col(col_idx as usize);
    let mut parts = Vec::new();
    let mut i = 0_usize;
    while i < rows_1based.len() {
        let start = rows_1based[i];
        let mut end = start;
        while i + 1 < rows_1based.len() && rows_1based[i + 1] == end + 1 {
            i += 1;
            end = rows_1based[i];
        }
        if start == end {
            parts.push(format!("{col_letter}{start}"));
        } else {
            parts.push(format!("{col_letter}{start}:{col_letter}{end}"));
        }
        i += 1;
    }
    Some(format!("=SUM({})", parts.join(",")))
}

struct AreaSubtotalParams<'a> {
    area_name: &'a str,
    worker_rows_1based: &'a [u32],
    total: MoneyCents,
    last_col_idx: u16,
    total_col_idx: Option<u16>,
    label_fmt: &'a Format,
    money_fmt: &'a Format,
}

fn write_area_subtotal_row(
    sheet: &mut rust_xlsxwriter::Worksheet,
    cursor: &mut u32,
    p: &AreaSubtotalParams<'_>,
) -> RhResult<Option<u32>> {
    let count = p.worker_rows_1based.len();
    if count == 0 || p.area_name.is_empty() {
        return Ok(None);
    }
    for c in 0..=p.last_col_idx {
        sheet
            .write_blank(*cursor, c, p.label_fmt)
            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
    }
    let lbl = format!("SUBTOTAL {} ({} plazas)", p.area_name.to_uppercase(), count);
    sheet
        .write_string_with_format(*cursor, 0, &lbl, p.label_fmt)
        .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
    if let Some(tot_col) = p.total_col_idx {
        if let Some(formula) = build_vertical_sum_formula(tot_col, p.worker_rows_1based) {
            sheet
                .write_formula_with_format(*cursor, tot_col, formula.as_str(), p.money_fmt)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?
                .set_formula_result(
                    *cursor,
                    tot_col,
                    &format!("{:.2}", p.total.to_excel_f64()),
                );
        } else {
            sheet
                .write_number_with_format(*cursor, tot_col, p.total.to_excel_f64(), p.money_fmt)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
        }
    }
    let written_row_1based = *cursor + 1;
    *cursor += 1;
    Ok(Some(written_row_1based))
}

/// Exporta libro `.xlsx` profesional con AutoFiltros, paneles inmovilizados, filas zebra,
/// filas grises para vacantes, subtotales por Área y round-trip 100% lossless.
pub fn export_months_with_schema_to_xlsx(
    path: &Path,
    sheets: &[(MonthRecord, Vec<WorkerRecord>)],
    schema: &[SchemaColumn],
) -> RhResult<()> {
    let mut wb = Workbook::new();

    let title_fmt = Format::new()
        .set_bold()
        .set_font_size(11.5)
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x0B3C52))
        .set_align(FormatAlign::Left)
        .set_border(FormatBorder::Thin);

    let header_fmt = Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x0F4C66))
        .set_align(FormatAlign::Center)
        .set_border(FormatBorder::Thin);

    let sep_fmt = Format::new()
        .set_bold()
        .set_font_color(Color::RGB(0x0F4C66))
        .set_background_color(Color::RGB(0xDCEEF3))
        .set_border(FormatBorder::Thin);

    let subtotal_label_fmt = Format::new()
        .set_bold()
        .set_font_color(Color::RGB(0x0F4C66))
        .set_background_color(Color::RGB(0xF1F7F9))
        .set_align(FormatAlign::Left)
        .set_border(FormatBorder::Thin);

    let subtotal_money_fmt = Format::new()
        .set_bold()
        .set_num_format("#,##0.00")
        .set_font_color(Color::RGB(0x0F4C66))
        .set_background_color(Color::RGB(0xF1F7F9))
        .set_align(FormatAlign::Right)
        .set_border(FormatBorder::Thin);

    let total_fmt = Format::new()
        .set_bold()
        .set_num_format("#,##0.00")
        .set_background_color(Color::RGB(0xE2E8F0))
        .set_align(FormatAlign::Right)
        .set_border(FormatBorder::Thin);

    let total_label_fmt = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xE2E8F0))
        .set_align(FormatAlign::Left)
        .set_border(FormatBorder::Thin);

    let money_even = Format::new()
        .set_num_format("#,##0.00")
        .set_align(FormatAlign::Right);
    let money_odd = Format::new()
        .set_num_format("#,##0.00")
        .set_background_color(Color::RGB(0xF8FAFC))
        .set_align(FormatAlign::Right);
    let money_vac = Format::new()
        .set_num_format("#,##0.00")
        .set_italic()
        .set_font_color(Color::RGB(0x64748B))
        .set_background_color(Color::RGB(0xF1F5F9))
        .set_align(FormatAlign::Right);

    let int_even = Format::new()
        .set_num_format("0")
        .set_align(FormatAlign::Right);
    let int_odd = Format::new()
        .set_num_format("0")
        .set_background_color(Color::RGB(0xF8FAFC))
        .set_align(FormatAlign::Right);
    let int_vac = Format::new()
        .set_num_format("0")
        .set_italic()
        .set_font_color(Color::RGB(0x64748B))
        .set_background_color(Color::RGB(0xF1F5F9))
        .set_align(FormatAlign::Right);

    let dec_even = Format::new()
        .set_num_format("0.##")
        .set_align(FormatAlign::Right);
    let dec_odd = Format::new()
        .set_num_format("0.##")
        .set_background_color(Color::RGB(0xF8FAFC))
        .set_align(FormatAlign::Right);
    let dec_vac = Format::new()
        .set_num_format("0.##")
        .set_italic()
        .set_font_color(Color::RGB(0x64748B))
        .set_background_color(Color::RGB(0xF1F5F9))
        .set_align(FormatAlign::Right);

    let ci_even = Format::new()
        .set_num_format("@")
        .set_align(FormatAlign::Left);
    let ci_odd = Format::new()
        .set_num_format("@")
        .set_background_color(Color::RGB(0xF8FAFC))
        .set_align(FormatAlign::Left);
    let ci_vac = Format::new()
        .set_num_format("@")
        .set_italic()
        .set_font_color(Color::RGB(0x64748B))
        .set_background_color(Color::RGB(0xF1F5F9))
        .set_align(FormatAlign::Left);

    let text_even = Format::new().set_align(FormatAlign::Left);
    let text_odd = Format::new()
        .set_background_color(Color::RGB(0xF8FAFC))
        .set_align(FormatAlign::Left);
    let text_vac = Format::new()
        .set_italic()
        .set_font_color(Color::RGB(0x64748B))
        .set_background_color(Color::RGB(0xF1F5F9))
        .set_align(FormatAlign::Left);

    let extra_cols = [EXPORT_COL_PLAZA_OCUPADA, EXPORT_COL_EN_MISION];
    let total_cols = schema.len() + extra_cols.len();
    let last_col_idx = total_cols.saturating_sub(1) as u16;
    let sum_col_indices: Vec<u16> = schema
        .iter()
        .enumerate()
        .filter(|(_, c)| c.sums_to_total && c.field_type == FieldType::Money)
        .map(|(idx, _)| idx as u16)
        .collect();
    let total_col_idx: Option<u16> = schema
        .iter()
        .position(|c| c.key == "total_calculado")
        .map(|i| i as u16);

    let mut used_names: HashSet<String> = HashSet::new();

    for (idx, (month, workers)) in sheets.iter().enumerate() {
        let sheet = wb.add_worksheet();
        let clean_raw: String = month
            .label
            .chars()
            .map(|c| {
                if matches!(c, '\\' | '/' | '?' | '*' | '[' | ']' | ':') {
                    ' '
                } else {
                    c
                }
            })
            .take(28)
            .collect();
        let mut tab_name = if clean_raw.trim().is_empty() {
            format!("Hoja {}", idx + 1)
        } else {
            clean_raw.trim().to_string()
        };
        if !used_names.insert(tab_name.clone()) {
            let prefix: String = tab_name.chars().take(24).collect();
            tab_name = format!("{prefix} ({})", idx + 1);
            used_names.insert(tab_name.clone());
        }
        sheet
            .set_name(&tab_name)
            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
        sheet.set_landscape();
        sheet.set_print_fit_to_pages(1, 0);
        sheet.set_screen_gridlines(true);

        let title = format!(
            "PLANTILLA Y NÓMINA — {} ({})",
            month.label.to_uppercase(),
            month.period
        );
        if last_col_idx > 0 {
            sheet
                .merge_range(0, 0, 0, last_col_idx, &title, &title_fmt)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
        } else {
            sheet
                .write_string_with_format(0, 0, &title, &title_fmt)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
        }
        sheet
            .set_row_height(0, 24.0)
            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
        sheet
            .set_row_height(1, 22.0)
            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;

        for (c, col) in schema.iter().enumerate() {
            sheet
                .write_string_with_format(1, c as u16, &col.label, &header_fmt)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
            let width_chars = ((col.width as f64) / 7.2).clamp(11.0, 44.0);
            sheet
                .set_column_width(c as u16, width_chars)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
            if !col.visible {
                sheet
                    .set_column_hidden(c as u16)
                    .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
            }
        }
        for (offset, label) in extra_cols.iter().enumerate() {
            let c = (schema.len() + offset) as u16;
            sheet
                .write_string_with_format(1, c, *label, &header_fmt)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
            sheet
                .set_column_width(c, 15.0)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
        }

        let freeze_cols = (schema.len().min(3)) as u16;
        sheet
            .set_freeze_panes(2, freeze_cols)
            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;

        let mut row_cursor: u32 = 2;
        let mut last_estamento = String::new();
        let mut area_worker_rows_1based: Vec<u32> = Vec::new();
        let mut subtotal_rows_1based: Vec<u32> = Vec::new();
        let mut area_total = MoneyCents::ZERO;
        let mut grand_total = MoneyCents::ZERO;
        let mut data_row_parity = 0_usize;

        for w in workers {
            if w.estamento != last_estamento {
                if !last_estamento.is_empty() {
                    if let Some(sub_row) = write_area_subtotal_row(
                        sheet,
                        &mut row_cursor,
                        &AreaSubtotalParams {
                            area_name: &last_estamento,
                            worker_rows_1based: &area_worker_rows_1based,
                            total: area_total,
                            last_col_idx,
                            total_col_idx,
                            label_fmt: &subtotal_label_fmt,
                            money_fmt: &subtotal_money_fmt,
                        },
                    )? {
                        subtotal_rows_1based.push(sub_row);
                    }
                }
                last_estamento = w.estamento.clone();
                area_worker_rows_1based.clear();
                area_total = MoneyCents::ZERO;
                data_row_parity = 0;
                let count = workers
                    .iter()
                    .filter(|x| x.estamento == last_estamento)
                    .count();
                let banner = format!("{} ({})", last_estamento.to_uppercase(), count);
                if last_col_idx > 0 {
                    sheet
                        .merge_range(row_cursor, 0, row_cursor, last_col_idx, &banner, &sep_fmt)
                        .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                } else {
                    sheet
                        .write_string_with_format(row_cursor, 0, &banner, &sep_fmt)
                        .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                }
                row_cursor += 1;
            }

            let (text_fmt, ci_fmt, money_fmt, int_fmt, dec_fmt) = if !w.plaza_ocupada {
                (&text_vac, &ci_vac, &money_vac, &int_vac, &dec_vac)
            } else if data_row_parity % 2 == 1 {
                (&text_odd, &ci_odd, &money_odd, &int_odd, &dec_odd)
            } else {
                (&text_even, &ci_even, &money_even, &int_even, &dec_even)
            };
            data_row_parity += 1;

            area_worker_rows_1based.push(row_cursor + 1);
            area_total = area_total + w.calculated_total_cents;
            grand_total = grand_total + w.calculated_total_cents;

            for (c, col) in schema.iter().enumerate() {
                let col_u16 = c as u16;
                match col.key.as_str() {
                    "id_tarjeta" => {
                        if let Some(cid) = w.id_tarjeta {
                            sheet
                                .write_number_with_format(row_cursor, col_u16, cid as f64, int_fmt)
                                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                        } else {
                            sheet
                                .write_blank(row_cursor, col_u16, text_fmt)
                                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                        }
                    }
                    "nombre" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.nombre, text_fmt)
                            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                    }
                    "categoria" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.categoria, text_fmt)
                            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                    }
                    "grupo" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.grupo, text_fmt)
                            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                    }
                    "ci" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.ci, ci_fmt)
                            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                    }
                    "plaza" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.plaza, text_fmt)
                            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                    }
                    "cargo" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.cargo, text_fmt)
                            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                    }
                    "estamento" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.estamento, text_fmt)
                            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                    }
                    "es_cuadro" => {
                        let txt = if w.es_cuadro { "Sí" } else { "No" };
                        sheet
                            .write_string_with_format(row_cursor, col_u16, txt, text_fmt)
                            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                    }
                    "vinculo" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.vinculo, text_fmt)
                            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                    }
                    "certificado_medico" => {
                        let txt = if w.certificado_medico { "Sí" } else { "No" };
                        sheet
                            .write_string_with_format(row_cursor, col_u16, txt, text_fmt)
                            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                    }
                    "licencia_maternidad" => {
                        let txt = if w.licencia_maternidad {
                            "Sí"
                        } else {
                            "No"
                        };
                        sheet
                            .write_string_with_format(row_cursor, col_u16, txt, text_fmt)
                            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                    }
                    "total_calculado" => {
                        if let Some(formula) =
                            build_horizontal_sum_formula(row_cursor + 1, &sum_col_indices)
                        {
                            sheet
                                .write_formula_with_format(
                                    row_cursor,
                                    col_u16,
                                    formula.as_str(),
                                    money_fmt,
                                )
                                .map_err(|e| RhError::ExcelWrite(e.to_string()))?
                                .set_formula_result(
                                    row_cursor,
                                    col_u16,
                                    &format!("{:.2}", w.calculated_total_cents.to_excel_f64()),
                                );
                        } else {
                            sheet
                                .write_number_with_format(
                                    row_cursor,
                                    col_u16,
                                    w.calculated_total_cents.to_excel_f64(),
                                    money_fmt,
                                )
                                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                        }
                    }
                    _ => match col.field_type {
                        FieldType::Money => {
                            let cents =
                                w.fields.get(&col.key).and_then(|v| v.as_i64()).unwrap_or(0);
                            sheet
                                .write_number_with_format(
                                    row_cursor,
                                    col_u16,
                                    MoneyCents(cents).to_excel_f64(),
                                    money_fmt,
                                )
                                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                        }
                        FieldType::Integer => {
                            if let Some(n) = w.fields.get(&col.key).and_then(|v| v.as_i64()) {
                                let num = n as f64;
                                sheet
                                    .write_number_with_format(row_cursor, col_u16, num, int_fmt)
                                    .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                            } else {
                                sheet
                                    .write_blank(row_cursor, col_u16, text_fmt)
                                    .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                            }
                        }
                        FieldType::DecimalPercent => {
                            if let Some(f) = w.fields.get(&col.key).and_then(|v| v.as_f64()) {
                                sheet
                                    .write_number_with_format(row_cursor, col_u16, f, dec_fmt)
                                    .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                            } else {
                                sheet
                                    .write_blank(row_cursor, col_u16, text_fmt)
                                    .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                            }
                        }
                        FieldType::Boolean => {
                            if let Some(b) = w.fields.get(&col.key).and_then(|v| v.as_bool()) {
                                let txt = if b { "Sí" } else { "No" };
                                sheet
                                    .write_string_with_format(row_cursor, col_u16, txt, text_fmt)
                                    .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                            } else {
                                sheet
                                    .write_blank(row_cursor, col_u16, text_fmt)
                                    .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                            }
                        }
                        FieldType::Ci11 => {
                            let val_str = w
                                .fields
                                .get(&col.key)
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            if !val_str.is_empty() {
                                sheet
                                    .write_string_with_format(row_cursor, col_u16, val_str, ci_fmt)
                                    .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                            } else {
                                sheet
                                    .write_blank(row_cursor, col_u16, ci_fmt)
                                    .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                            }
                        }
                        _ => {
                            let val_str = w
                                .fields
                                .get(&col.key)
                                .map(|v| match v {
                                    serde_json::Value::String(s) => s.clone(),
                                    serde_json::Value::Null => String::new(),
                                    other => other.to_string(),
                                })
                                .unwrap_or_default();
                            sheet
                                .write_string_with_format(row_cursor, col_u16, &val_str, text_fmt)
                                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                        }
                    },
                }
            }
            let base_extra = schema.len() as u16;
            let occ_txt = if w.plaza_ocupada { "Sí" } else { "No" };
            let mis_txt = if w.en_mision { "Sí" } else { "No" };
            sheet
                .write_string_with_format(row_cursor, base_extra, occ_txt, text_fmt)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
            sheet
                .write_string_with_format(row_cursor, base_extra + 1, mis_txt, text_fmt)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
            row_cursor += 1;
        }

        if !last_estamento.is_empty() {
            if let Some(sub_row) = write_area_subtotal_row(
                sheet,
                &mut row_cursor,
                &AreaSubtotalParams {
                    area_name: &last_estamento,
                    worker_rows_1based: &area_worker_rows_1based,
                    total: area_total,
                    last_col_idx,
                    total_col_idx,
                    label_fmt: &subtotal_label_fmt,
                    money_fmt: &subtotal_money_fmt,
                },
            )? {
                subtotal_rows_1based.push(sub_row);
            }
        }

        if !workers.is_empty() {
            sheet
                .autofilter(1, 0, row_cursor - 1, last_col_idx)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
            for c in 0..=last_col_idx {
                sheet
                    .write_blank(row_cursor, c, &total_label_fmt)
                    .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
            }
            sheet
                .write_string_with_format(
                    row_cursor,
                    0,
                    format!("TOTAL GENERAL ({} plazas)", workers.len()),
                    &total_label_fmt,
                )
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
            if let Some(tot_col) = total_col_idx {
                if let Some(formula) = build_vertical_sum_formula(tot_col, &subtotal_rows_1based) {
                    sheet
                        .write_formula_with_format(
                            row_cursor,
                            tot_col,
                            formula.as_str(),
                            &total_fmt,
                        )
                        .map_err(|e| RhError::ExcelWrite(e.to_string()))?
                        .set_formula_result(
                            row_cursor,
                            tot_col,
                            &format!("{:.2}", grand_total.to_excel_f64()),
                        );
                } else {
                    sheet
                        .write_number_with_format(
                            row_cursor,
                            tot_col,
                            grand_total.to_excel_f64(),
                            &total_fmt,
                        )
                        .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                }
            }
        }
    }

    wb.save(path)
        .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
    Ok(())
}

/// Conserva compatibilidad con llamadas directas sin conexión.
pub fn export_months_to_xlsx(
    path: &Path,
    sheets: &[(MonthRecord, Vec<WorkerRecord>)],
) -> RhResult<()> {
    let mem = Connection::open_in_memory()?;
    crate::db::run_migrations(&mem)?;
    let schema: Vec<SchemaColumn> = get_schema(&mem)?
        .into_iter()
        .filter(|c| c.exportable)
        .collect();
    export_months_with_schema_to_xlsx(path, sheets, &schema)
}
