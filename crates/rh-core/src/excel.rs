use calamine::{open_workbook_auto, Data, Reader};
use chrono::{NaiveDate, Utc};
use rusqlite::{params, Connection};
use rust_xlsxwriter::{Color, Format, FormatAlign, Workbook};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use uuid::Uuid;

use crate::audit::{audit_month_workers, save_audit_items};
use crate::auth::{record_auth_audit, require_admin, require_can_export};
use crate::ci::{normalize_grupo, validate_period, Ci11};
use crate::db::create_verified_backup;
use crate::error::{RhError, RhResult};
use crate::models::{
    AuditItem, AuditSeverity, AuditStatus, CatalogItem, ExportScope, FieldType, ImportSheetMapping,
    ImportSummary, MonthRecord, SchemaColumn, SheetPreview, UserAccount, WorkerRecord, ESTAMENTOS,
};
use crate::money::MoneyCents;
use crate::service::{get_catalogs, get_schema, list_months};

/// Etiquetas fijas de los dos indicadores booleanos base exportados tras el esquema dinámico.
/// Orden estable de exportación:
/// 1. Todas las columnas exportables de `schema_columns` ordenadas por `sort_order`.
/// 2. `Plaza cubierta` (`plaza_ocupada`).
/// 3. `En misión` (`en_mision`).
///
/// Campos internos excluidos explícitamente de Excel (sin representación funcional de nómina):
/// - `id`: UUID interno de SQLite (al reimportar se genera un identificador nuevo).
/// - `month_id`: clave foránea al periodo de SQLite (se define al importar la hoja).
/// - `row_order`: posición interna de ordenación (recalculada desde el orden de filas).
/// - `updated_at`: marca de tiempo interna de auditoría de última escritura.
/// - `excel_total_cents`: valor auxiliar de contraste solo presente al importar hojas heredadas.
pub const EXPORT_COL_PLAZA_OCUPADA: &str = "Plaza cubierta";
pub const EXPORT_COL_EN_MISION: &str = "En misión";

/// Mapa oficial de columnas de la hoja tipo `FEBRERO` (índices 0-based).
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
    pub row_errors: Vec<String>,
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

fn resolve_col_index(key: &str, default_idx: usize, overrides: &BTreeMap<String, String>) -> usize {
    overrides
        .get(key)
        .and_then(|s| excel_col_to_index(s))
        .unwrap_or(default_idx)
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

/// Detecta si una fila es separadora de estamento o subsección de vínculo
/// (Pluriempleo / Contrato Determinado).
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

fn detect_dynamic_header_map(
    header_row: Option<&Vec<Data>>,
    schema: &[SchemaColumn],
) -> Option<HashMap<String, usize>> {
    let row = header_row?;
    if schema.is_empty() {
        return None;
    }
    let mut map: HashMap<String, usize> = HashMap::new();
    for (idx, cell) in row.iter().enumerate() {
        let norm = normalize_separator_text(&cell_to_text(cell));
        if norm.is_empty() {
            continue;
        }
        if norm == "plaza cubierta" || norm == "plaza_ocupada" || norm == "plaza ocupada" {
            map.insert("__plaza_ocupada".to_string(), idx);
            continue;
        }
        if norm == "en mision" || norm == "en_mision" {
            map.insert("__en_mision".to_string(), idx);
            continue;
        }
        for col in schema {
            let label_norm = normalize_separator_text(&col.label);
            let key_norm = normalize_separator_text(&col.key);
            if norm == label_norm || norm == key_norm {
                map.entry(col.key.clone()).or_insert(idx);
                break;
            }
        }
    }
    if map.contains_key("nombre") && map.contains_key("ci") && map.len() >= 4 {
        Some(map)
    } else {
        None
    }
}

fn is_base_field_key(key: &str) -> bool {
    matches!(
        key,
        "nombre"
            | "categoria"
            | "grupo"
            | "ci"
            | "cargo"
            | "estamento"
            | "vinculo"
            | "plaza"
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

/// Lee y procesa una sola hoja `.xlsx` desde `rh-core`
/// (evita dependencias `calamine` en la capa UI).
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
    let mut wb = open_workbook_auto(path).map_err(|e| RhError::ExcelRead(e.to_string()))?;
    let range = wb
        .worksheet_range(sheet_name)
        .map_err(|e| RhError::ExcelRead(format!("Hoja '{sheet_name}': {e}")))?;
    let rows: Vec<Vec<Data>> = range.rows().map(|r| r.to_vec()).collect();
    Ok(parse_sheet_rows_with_schema(
        month_id, &rows, overrides, schema,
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

/// Procesa las filas desde fila 3 (índice 2) respetando la estructura oficial FEBRERO
/// y mapeos de columna personalizados si fueron indicados por el usuario.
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
    if overrides.is_empty() {
        if let Some(header_map) = detect_dynamic_header_map(rows.get(1), schema) {
            return parse_sheet_rows_by_headers(month_id, rows, schema, &header_map);
        }
    }
    parse_sheet_rows_positional(month_id, rows, overrides)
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

fn parse_sheet_rows_by_headers(
    month_id: &str,
    rows: &[Vec<Data>],
    schema: &[SchemaColumn],
    header_map: &HashMap<String, usize>,
) -> ParsedSheetResult {
    let mut workers = Vec::new();
    let mut audit_items = Vec::new();
    let mut detected_separators = Vec::new();
    let mut row_errors = Vec::new();
    let mut separators_skipped = 0_usize;
    let mut current_estamento = "Sin clasificar".to_string();
    let mut current_vinculo = "Plantilla".to_string();
    let mut total_excel = MoneyCents::ZERO;
    let mut total_calc = MoneyCents::ZERO;
    let mut seen_slots: HashSet<(String, String)> = HashSet::new();
    let now = Utc::now().to_rfc3339();

    for (idx, row) in rows.iter().enumerate().skip(2) {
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

        let ci_res = match col_d_cell {
            Data::Float(f) => Ci11::from_excel_numeric(*f),
            Data::Int(i) => Ci11::from_excel_numeric(*i as f64),
            _ => Ci11::parse(&col_d_text),
        };
        let ci_string = match ci_res {
            Ok(ci) => ci.into_inner(),
            Err(e) => {
                let err_txt = format!("Fila {}: CI inválido en '{col_a}' ({e}).", idx + 1);
                row_errors.push(err_txt);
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
        };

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
                            worker_name: col_a.clone(),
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

        let excel_total_cents = cell_at(header_map, row, "total_calculado").and_then(|c| match c {
            Data::Empty => None,
            _ => parse_money_cell(c).ok(),
        });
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
        let estamento = cell_at(header_map, row, "estamento")
            .map(cell_to_text)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| current_estamento.clone());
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
        if !seen_slots.insert((ci_string.clone(), plaza.clone())) {
            let prefix = if vinculo == "Pluriempleo" {
                "Pluriempleo"
            } else {
                row_errors.push(format!(
                    "Fila {}: CI '{ci_string}' duplicado en plaza '{plaza}' ({col_a}).",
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

        let plaza_ocupada = cell_at(header_map, row, "__plaza_ocupada")
            .and_then(|c| parse_bool_cell(c).ok().flatten())
            .unwrap_or(!col_d_text.is_empty());
        let en_mision = cell_at(header_map, row, "__en_mision")
            .and_then(|c| parse_bool_cell(c).ok().flatten())
            .unwrap_or_else(|| {
                vinculo.to_lowercase().contains("misión") || col_e.to_lowercase().contains("misión")
            });

        workers.push(WorkerRecord {
            id: worker_id,
            month_id: month_id.to_string(),
            row_order: idx as i64,
            estamento,
            nombre: col_a,
            categoria: col_b,
            grupo: grupo_norm,
            ci: ci_string,
            plaza,
            cargo: col_e,
            vinculo,
            plaza_ocupada,
            en_mision,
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
        row_errors,
    }
}

fn parse_sheet_rows_positional(
    month_id: &str,
    rows: &[Vec<Data>],
    overrides: &BTreeMap<String, String>,
) -> ParsedSheetResult {
    let mut workers = Vec::new();
    let mut audit_items = Vec::new();
    let mut detected_separators = Vec::new();
    let mut row_errors = Vec::new();
    let mut separators_skipped = 0_usize;
    let mut current_estamento = "Sin clasificar".to_string();
    let mut current_vinculo = "Plantilla".to_string();
    let mut total_excel = MoneyCents::ZERO;
    let mut total_calc = MoneyCents::ZERO;
    let mut seen_slots: HashSet<(String, String)> = HashSet::new();
    let now = Utc::now().to_rfc3339();

    let idx_nombre = resolve_col_index("nombre", 0, overrides);
    let idx_cat = resolve_col_index("categoria", 1, overrides);
    let idx_grupo = resolve_col_index("grupo", 2, overrides);
    let idx_ci = resolve_col_index("ci", 3, overrides);
    let idx_cargo = resolve_col_index("cargo", 4, overrides);
    let idx_antig_anios = resolve_col_index("antig_anios", 6, overrides);
    let idx_total_z = resolve_col_index("total_calculado", 25, overrides);

    for (idx, row) in rows.iter().enumerate().skip(2) {
        let get = |c: usize| row.get(c).unwrap_or(&Data::Empty);
        let col_a = cell_to_text(get(idx_nombre));
        let col_b = cell_to_text(get(idx_cat));
        let col_c = cell_to_text(get(idx_grupo));
        let col_d_cell = get(idx_ci);
        let col_d_text = cell_to_text(col_d_cell);
        let col_e = cell_to_text(get(idx_cargo));
        let idx_sal = resolve_col_index("sal_escala", 5, overrides);
        let col_f = cell_to_text(get(idx_sal));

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

        let ci_res = match col_d_cell {
            Data::Float(f) => Ci11::from_excel_numeric(*f),
            Data::Int(i) => Ci11::from_excel_numeric(*i as f64),
            _ => Ci11::parse(&col_d_text),
        };
        let ci_string = match ci_res {
            Ok(ci) => ci.into_inner(),
            Err(e) => {
                let err_txt = format!("Fila {}: CI inválido en '{col_a}' ({e}).", idx + 1);
                row_errors.push(err_txt);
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
        };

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
                    let msg =
                        format!("Fila {row_num}: monto inválido en '{key}' ({err_msg}). Sin cero.");
                    row_errors.push(msg.clone());
                    audit_items.push(AuditItem {
                        id: Uuid::new_v4().to_string(),
                        month_id: month_id.to_string(),
                        worker_id: Some(worker_id.clone()),
                        worker_name: col_a.clone(),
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

        let excel_total_cents = match get(idx_total_z) {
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

        let mut plaza = if current_vinculo == "Pluriempleo" {
            "Pluriempleo".to_string()
        } else {
            "Plantilla".to_string()
        };

        if !seen_slots.insert((ci_string.clone(), plaza.clone())) {
            if current_vinculo == "Pluriempleo" {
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
                    "Fila {}: CI '{ci_string}' duplicado en plaza '{plaza}' ({col_a}).",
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
            estamento: current_estamento.clone(),
            nombre: col_a,
            categoria: col_b,
            grupo: grupo_norm,
            ci: ci_string,
            plaza,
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
    require_admin(actor)?;
    let selected: Vec<ImportSheetMapping> = mappings.into_iter().filter(|m| m.selected).collect();
    if selected.is_empty() {
        let msg = "Seleccione al menos una hoja para importar.";
        return Err(RhError::Validation(msg.into()));
    }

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
            if !map.replace_existing {
                let p = &map.target_period;
                let msg = format!(
                    "Periodo {p} ya existe. Activa 'Reemplazar mes tras respaldo' para continuar."
                );
                return Err(RhError::Conflict(msg));
            }
        }
    }

    let backup = create_verified_backup(conn, db_path)?;
    let schema = get_schema(conn)?;
    let catalogs = get_catalogs(conn)?;
    let mut summaries = Vec::new();

    for map in selected {
        let month_id = format!("m-{}", Uuid::new_v4());
        let parsed = read_sheet_for_import_with_schema(
            excel_path,
            &map.sheet_name,
            &month_id,
            &map.column_overrides,
            &schema,
        )?;
        let now = Utc::now().to_rfc3339();
        let mut combined_audit = parsed.audit_items;
        let extra_audit = audit_month_workers(&month_id, &parsed.workers);
        for item in extra_audit {
            if item.kind == "duplicate_ci" {
                combined_audit.push(item);
            }
        }
        let cat_audit = find_unknown_catalog_items(&month_id, &parsed.workers, &catalogs);
        combined_audit.extend(cat_audit);

        let tx = conn.transaction()?;
        if map.replace_existing {
            tx.execute(
                "DELETE FROM months WHERE period = ?1",
                params![map.target_period],
            )?;
        }
        tx.execute(
            "INSERT INTO months (
                month_id, period, label, closed, source_note, created_at, updated_at
             ) VALUES (?1, ?2, ?3, 0, ?4, ?5, ?5)",
            params![
                month_id,
                map.target_period,
                map.sheet_name,
                format!("Importado desde Excel ({})", map.sheet_name),
                now
            ],
        )?;

        for w in &parsed.workers {
            tx.execute(
                "INSERT INTO workers (
                    id, month_id, row_order, estamento, nombre, categoria, grupo, ci, plaza, cargo,
                    vinculo, plaza_ocupada, en_mision, excel_total_cents, fields_json,
                    calculated_total_cents, updated_at
                ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10,
                    ?11, ?12, ?13, ?14, ?15, ?16, ?17
                )",
                params![
                    w.id,
                    month_id,
                    w.row_order,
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
                    w.excel_total_cents.map(|m| m.0),
                    serde_json::to_string(&w.fields)?,
                    w.calculated_total_cents.0,
                    now
                ],
            )?;
        }
        save_audit_items(&tx, &combined_audit)?;
        tx.commit()?;

        let detail = format!(
            "Importada hoja '{}' → {} ({} trabajadores, {} hallazgos)",
            map.sheet_name,
            map.target_period,
            parsed.workers.len(),
            combined_audit.len()
        );
        record_auth_audit(
            conn,
            "excel_import",
            &actor.username,
            Some(&actor.id),
            true,
            &detail,
        )?;

        summaries.push(ImportSummary {
            month_id,
            period: map.target_period,
            imported_workers: parsed.workers.len(),
            separators_skipped: parsed.separators_skipped,
            audit_items_created: combined_audit.len(),
            backup_path: Some(backup.path.clone()),
            row_errors: parsed.row_errors,
        });
    }

    Ok(summaries)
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
            let mut stmt = conn.prepare(
                "SELECT id, month_id, row_order, estamento, nombre, categoria, grupo, ci, plaza,
                        cargo, vinculo, plaza_ocupada, en_mision, excel_total_cents, fields_json,
                        calculated_total_cents, updated_at
                 FROM workers WHERE month_id = ?1
                 ORDER BY estamento ASC, row_order ASC, nombre ASC",
            )?;
            let workers = stmt
                .query_map(params![m.month_id], |r| {
                    let fjson: String = r.get(14)?;
                    let fields: BTreeMap<String, serde_json::Value> =
                        serde_json::from_str(&fjson).unwrap_or_default();
                    Ok(WorkerRecord {
                        id: r.get(0)?,
                        month_id: r.get(1)?,
                        row_order: r.get(2)?,
                        estamento: r.get(3)?,
                        nombre: r.get(4)?,
                        categoria: r.get(5)?,
                        grupo: r.get(6)?,
                        ci: r.get(7)?,
                        plaza: r.get(8)?,
                        cargo: r.get(9)?,
                        vinculo: r.get(10)?,
                        plaza_ocupada: r.get::<_, i64>(11)? != 0,
                        en_mision: r.get::<_, i64>(12)? != 0,
                        excel_total_cents: r.get::<_, Option<i64>>(13)?.map(MoneyCents),
                        fields,
                        calculated_total_cents: MoneyCents(r.get(15)?),
                        updated_at: r.get(16)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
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

/// Exporta libro real `.xlsx` mediante `rust_xlsxwriter` usando las columnas del esquema SQLite.
pub fn export_months_with_schema_to_xlsx(
    path: &Path,
    sheets: &[(MonthRecord, Vec<WorkerRecord>)],
    schema: &[SchemaColumn],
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

    let total_fmt = Format::new()
        .set_bold()
        .set_num_format("#,##0.00")
        .set_background_color(Color::RGB(0xEDF2F7))
        .set_align(FormatAlign::Right)
        .set_border(rust_xlsxwriter::FormatBorder::Thin);

    let total_label_fmt = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xEDF2F7))
        .set_align(FormatAlign::Left)
        .set_border(rust_xlsxwriter::FormatBorder::Thin);

    let money_fmt = Format::new()
        .set_num_format("#,##0.00")
        .set_align(FormatAlign::Right);

    let int_fmt = Format::new()
        .set_num_format("0")
        .set_align(FormatAlign::Right);

    let dec_fmt = Format::new()
        .set_num_format("0.##")
        .set_align(FormatAlign::Right);

    let ci_fmt = Format::new()
        .set_num_format("@")
        .set_align(FormatAlign::Left);

    let text_fmt = Format::new().set_align(FormatAlign::Left);

    let extra_cols = [EXPORT_COL_PLAZA_OCUPADA, EXPORT_COL_EN_MISION];
    let total_cols = schema.len() + extra_cols.len();
    let last_col_idx = total_cols.saturating_sub(1) as u16;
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

        let title = format!(
            "PLANTILLA Y NÓMINA — {} ({})",
            month.label.to_uppercase(),
            month.period
        );
        if last_col_idx > 0 {
            sheet
                .merge_range(0, 0, 0, last_col_idx, &title, &header_fmt)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
        } else {
            sheet
                .write_string_with_format(0, 0, &title, &header_fmt)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
        }

        for (c, col) in schema.iter().enumerate() {
            sheet
                .write_string_with_format(1, c as u16, &col.label, &header_fmt)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
            let width_chars = ((col.width as f64) / 7.5).clamp(10.0, 42.0);
            sheet.set_column_width(c as u16, width_chars).ok();
        }
        for (offset, label) in extra_cols.iter().enumerate() {
            let c = (schema.len() + offset) as u16;
            sheet
                .write_string_with_format(1, c, *label, &header_fmt)
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
            sheet.set_column_width(c, 15.0).ok();
        }

        let mut row_cursor: u32 = 2;
        let mut last_estamento = String::new();
        let mut grand_total = MoneyCents::ZERO;

        for w in workers {
            if w.estamento != last_estamento {
                last_estamento = w.estamento.clone();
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

            grand_total = grand_total + w.calculated_total_cents;

            for (c, col) in schema.iter().enumerate() {
                let col_u16 = c as u16;
                match col.key.as_str() {
                    "nombre" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.nombre, &text_fmt)
                            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                    }
                    "categoria" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.categoria, &text_fmt)
                            .ok();
                    }
                    "grupo" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.grupo, &text_fmt)
                            .ok();
                    }
                    "ci" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.ci, &ci_fmt)
                            .ok();
                    }
                    "plaza" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.plaza, &text_fmt)
                            .ok();
                    }
                    "cargo" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.cargo, &text_fmt)
                            .ok();
                    }
                    "estamento" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.estamento, &text_fmt)
                            .ok();
                    }
                    "vinculo" => {
                        sheet
                            .write_string_with_format(row_cursor, col_u16, &w.vinculo, &text_fmt)
                            .ok();
                    }
                    "total_calculado" => {
                        sheet
                            .write_number_with_format(
                                row_cursor,
                                col_u16,
                                w.calculated_total_cents.to_excel_f64(),
                                &money_fmt,
                            )
                            .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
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
                                    &money_fmt,
                                )
                                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
                        }
                        FieldType::Integer => {
                            if let Some(n) = w.fields.get(&col.key).and_then(|v| v.as_i64()) {
                                sheet
                                    .write_number_with_format(
                                        row_cursor, col_u16, n as f64, &int_fmt,
                                    )
                                    .ok();
                            }
                        }
                        FieldType::DecimalPercent => {
                            if let Some(f) = w.fields.get(&col.key).and_then(|v| v.as_f64()) {
                                sheet
                                    .write_number_with_format(row_cursor, col_u16, f, &dec_fmt)
                                    .ok();
                            }
                        }
                        FieldType::Boolean => {
                            if let Some(b) = w.fields.get(&col.key).and_then(|v| v.as_bool()) {
                                let txt = if b { "Sí" } else { "No" };
                                sheet
                                    .write_string_with_format(row_cursor, col_u16, txt, &text_fmt)
                                    .ok();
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
                                    .write_string_with_format(row_cursor, col_u16, val_str, &ci_fmt)
                                    .ok();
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
                                .write_string_with_format(row_cursor, col_u16, &val_str, &text_fmt)
                                .ok();
                        }
                    },
                }
            }
            let base_extra = schema.len() as u16;
            let occ_txt = if w.plaza_ocupada { "Sí" } else { "No" };
            let mis_txt = if w.en_mision { "Sí" } else { "No" };
            sheet
                .write_string_with_format(row_cursor, base_extra, occ_txt, &text_fmt)
                .ok();
            sheet
                .write_string_with_format(row_cursor, base_extra + 1, mis_txt, &text_fmt)
                .ok();
            row_cursor += 1;
        }

        if !workers.is_empty() {
            sheet
                .write_string_with_format(
                    row_cursor,
                    0,
                    format!("TOTAL GENERAL ({} plazas)", workers.len()),
                    &total_label_fmt,
                )
                .map_err(|e| RhError::ExcelWrite(e.to_string()))?;
            for (c, col) in schema.iter().enumerate() {
                if col.key == "total_calculado" {
                    sheet
                        .write_number_with_format(
                            row_cursor,
                            c as u16,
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
