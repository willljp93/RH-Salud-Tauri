use serde::{Deserialize, Serialize};
use std::fmt;

use crate::error::{RhError, RhResult};

/// Dinero almacenado estrictamente en centavos `i64`. Nunca coma flotante.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MoneyCents(pub i64);

impl MoneyCents {
    pub const ZERO: Self = Self(0);

    pub fn from_units_and_cents(units: i64, cents: i64) -> RhResult<Self> {
        let scaled = units
            .checked_mul(100)
            .ok_or_else(|| RhError::Validation("Desbordamiento monetario en unidades.".into()))?;
        let total = if scaled >= 0 {
            scaled.checked_add(cents)
        } else {
            scaled.checked_sub(cents)
        }
        .ok_or_else(|| RhError::Validation("Desbordamiento monetario al sumar centavos.".into()))?;
        Ok(Self(total))
    }

    /// Parsea texto en formato cubano/español (`4.500` -> 450000 centavos, `4.500,25` -> 450025).
    /// Valores inválidos devuelven `Err` para enviarse a Auditoría; jamás cero silencioso.
    pub fn parse_cuban(raw: &str) -> RhResult<Self> {
        let trimmed = raw
            .trim()
            .replace("CUP", "")
            .replace('$', "")
            .replace('\u{00a0}', "")
            .replace(' ', "");

        if trimmed.is_empty() || trimmed == "-" {
            let msg = format!("Importe monetario vacío o inválido: '{raw}'");
            return Err(RhError::Validation(msg));
        }

        let (negative, body) = if let Some(rest) = trimmed.strip_prefix('-') {
            (true, rest)
        } else if let Some(rest) = trimmed.strip_prefix('+') {
            (false, rest)
        } else {
            (false, trimmed.as_str())
        };

        if body.is_empty()
            || !body
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
        {
            let msg = format!("Caracteres inválidos en importe: '{raw}'");
            return Err(RhError::Validation(msg));
        }

        // Regla estricta cubana/española:
        // - Si contiene coma y punto: punto = miles, coma = decimal.
        // - Si contiene solo punto(s):
        //     - Exactamente 1 punto con 3 dígitos después (p.ej. `4.500`) => MILES (4500 CUP).
        //     - Múltiples puntos separados por 3 dígitos (p.ej. `1.250.000`) => MILES.
        //     - Punto con 1 o 2 dígitos después (p.ej. `125.50`) => decimal de celda Excel cruda.
        // - Si contiene solo coma: coma = decimal.
        let has_comma = body.contains(',');
        let has_dot = body.contains('.');

        let (int_part, dec_part): (String, String) = match (has_dot, has_comma) {
            (true, true) => {
                let last_comma = body.rfind(',').unwrap_or(0);
                let last_dot = body.rfind('.').unwrap_or(0);
                if last_comma > last_dot {
                    // Estándar cubano/español: 4.500,25
                    let int_s = body[..last_comma].replace('.', "");
                    let dec_s = body[last_comma + 1..].to_string();
                    (int_s, dec_s)
                } else {
                    // Importación rara US: 4,500.25
                    let int_s = body[..last_dot].replace(',', "");
                    let dec_s = body[last_dot + 1..].to_string();
                    (int_s, dec_s)
                }
            }
            (true, false) => {
                let parts: Vec<&str> = body.split('.').collect();
                let is_thousands = parts.len() > 1
                    && parts[1..].iter().all(|p| p.len() == 3)
                    && !parts[0].is_empty();
                if is_thousands {
                    (parts.join(""), String::new())
                } else if parts.len() == 2 && parts[1].len() <= 2 {
                    (parts[0].to_string(), parts[1].to_string())
                } else {
                    return Err(RhError::Validation(format!(
                        "Formato de puntos ambiguo o inválido en importe: '{raw}'"
                    )));
                }
            }
            (false, true) => {
                let parts: Vec<&str> = body.split(',').collect();
                if parts.len() == 2 && parts[1].len() <= 2 {
                    (parts[0].to_string(), parts[1].to_string())
                } else {
                    return Err(RhError::Validation(format!(
                        "Formato de coma inválido en importe: '{raw}'"
                    )));
                }
            }
            (false, false) => (body.to_string(), String::new()),
        };

        if int_part.is_empty() || !int_part.chars().all(|c| c.is_ascii_digit()) {
            let msg = format!("Parte entera inválida en importe: '{raw}'");
            return Err(RhError::Validation(msg));
        }
        if dec_part.len() > 2 || !dec_part.chars().all(|c| c.is_ascii_digit()) {
            return Err(RhError::Validation(format!(
                "Parte decimal inválida (máx. 2 dígitos) en importe: '{raw}'"
            )));
        }

        let units: i64 = int_part
            .parse()
            .map_err(|_| RhError::Validation(format!("Número fuera de rango: '{raw}'")))?;
        let cents: i64 = match dec_part.len() {
            0 => 0,
            1 => dec_part.parse::<i64>().unwrap_or(0) * 10,
            2 => dec_part.parse::<i64>().unwrap_or(0),
            _ => unreachable!(),
        };

        let mut value = Self::from_units_and_cents(units, cents)?;
        if negative {
            value = Self(-value.0);
        }
        Ok(value)
    }

    /// Formatea en estilo cubano/español: `450000` -> `"4.500,00"`.
    pub fn format_cuban(self) -> String {
        let negative = self.0 < 0;
        let abs = self.0.unsigned_abs();
        let units = abs / 100;
        let cents = abs % 100;
        let u_str = units.to_string();
        let mut grouped = String::with_capacity(u_str.len() + u_str.len() / 3);
        for (i, ch) in u_str.chars().rev().enumerate() {
            if i > 0 && i % 3 == 0 {
                grouped.push('.');
            }
            grouped.push(ch);
        }
        let int_fmt: String = grouped.chars().rev().collect();
        if negative {
            format!("-{int_fmt},{cents:02}")
        } else {
            format!("{int_fmt},{cents:02}")
        }
    }

    /// Convierte de valor entero/numérico de celda Excel con redondeo explícito half-away-from-zero.
    /// Solo se usa en el borde de lectura de `calamine`, nunca para aritmética interna.
    pub fn from_excel_f64_checked(value: f64) -> RhResult<Self> {
        if !value.is_finite() {
            return Err(RhError::Validation(
                "Valor Excel no finito (NaN/Inf).".into(),
            ));
        }
        let cents = (value * 100.0).round();
        if cents < (i64::MIN as f64) || cents > (i64::MAX as f64) {
            return Err(RhError::Validation(
                "Importe Excel fuera de rango i64.".into(),
            ));
        }
        Ok(Self(cents as i64))
    }

    /// Valor decimal solo al borde de escritura en `rust_xlsxwriter`.
    pub fn to_excel_f64(self) -> f64 {
        (self.0 as f64) / 100.0
    }
}

impl fmt::Display for MoneyCents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} CUP", self.format_cuban())
    }
}

impl std::ops::Add for MoneyCents {
    type Output = Self;
    fn add(self, rhs: Self) -> Self::Output {
        Self(self.0.saturating_add(rhs.0))
    }
}

impl std::ops::Sub for MoneyCents {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self::Output {
        Self(self.0.saturating_sub(rhs.0))
    }
}
