//! Diseño de registro: qué campos tiene, dónde empiezan y cómo se decodifican.
//!
//! Formato de texto, un campo por línea (posiciones 1-based, como en los
//! diseños de registro del mainframe):
//!
//! ```text
//! record_length 47
//! # nombre    inicio  largo  tipo    decimales
//! cuenta      1       10     char
//! saldo       31      7      packed  2
//! ```

use std::fmt;

use crate::decode::{self, DecodeError, Value};
use crate::ebcdic;

/// Tipo de dato de un campo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldType {
    /// Texto EBCDIC (`PIC X`).
    Char,
    /// Decimal zonado (`PIC S9` DISPLAY).
    Zoned,
    /// Decimal empaquetado (`COMP-3`).
    Packed,
    /// Binario big-endian (`COMP`).
    Binary,
    /// Bytes crudos en hexadecimal.
    Hex,
}

impl FieldType {
    fn parse(s: &str) -> Option<FieldType> {
        match s.to_ascii_lowercase().as_str() {
            "char" | "x" => Some(FieldType::Char),
            "zoned" | "display" => Some(FieldType::Zoned),
            "packed" | "comp-3" => Some(FieldType::Packed),
            "binary" | "comp" => Some(FieldType::Binary),
            "hex" => Some(FieldType::Hex),
            _ => None,
        }
    }

    /// Nombre del tipo, como se escribe en el layout.
    pub fn name(self) -> &'static str {
        match self {
            FieldType::Char => "char",
            FieldType::Zoned => "zoned",
            FieldType::Packed => "packed",
            FieldType::Binary => "binary",
            FieldType::Hex => "hex",
        }
    }

    fn is_numeric(self) -> bool {
        matches!(
            self,
            FieldType::Zoned | FieldType::Packed | FieldType::Binary
        )
    }
}

/// Un campo del registro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub start: usize,
    pub length: usize,
    pub kind: FieldType,
    pub scale: u32,
    /// Formato original cuando el layout sale de un fuente (por ejemplo `P11.2` en Natural).
    pub source: String,
}

/// Error en el archivo de layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line == 0 {
            write!(f, "layout: {}", self.message)
        } else {
            write!(f, "layout, línea {}: {}", self.line, self.message)
        }
    }
}

impl std::error::Error for LayoutError {}

/// Error al decodificar un campo de un registro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    pub field: String,
    pub source: DecodeError,
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "campo {}: {}", self.field, self.source)
    }
}

impl std::error::Error for FieldError {}

/// Diseño de registro completo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub record_length: usize,
    pub fields: Vec<Field>,
}

fn err(line: usize, message: impl Into<String>) -> LayoutError {
    LayoutError {
        line,
        message: message.into(),
    }
}

fn number<T: std::str::FromStr>(line: usize, what: &str, s: &str) -> Result<T, LayoutError> {
    match s.parse() {
        Ok(v) => Ok(v),
        Err(_) => Err(err(line, format!("{what} inválido: {s}"))),
    }
}

impl Layout {
    /// Interpreta y valida un layout.
    pub fn parse(text: &str) -> Result<Layout, LayoutError> {
        let mut record_length = None;
        let mut fields = Vec::new();

        for (i, raw) in text.lines().enumerate() {
            let line = i + 1;
            let content = raw.split('#').next().unwrap_or("").trim();
            if content.is_empty() {
                continue;
            }
            let tokens: Vec<&str> = content.split_whitespace().collect();
            if tokens[0] == "record_length" {
                let value = tokens.get(1).copied().unwrap_or("");
                record_length = Some(number(line, "record_length", value)?);
                continue;
            }
            if !(4..=5).contains(&tokens.len()) {
                return Err(err(
                    line,
                    "se esperaba: nombre inicio largo tipo [decimales]",
                ));
            }
            let kind = FieldType::parse(tokens[3])
                .ok_or_else(|| err(line, format!("tipo desconocido: {}", tokens[3])))?;
            let field = Field {
                name: tokens[0].to_string(),
                start: number(line, "inicio", tokens[1])?,
                length: number(line, "largo", tokens[2])?,
                kind,
                scale: match tokens.get(4) {
                    Some(s) => number(line, "decimales", s)?,
                    None => 0,
                },
                source: String::new(),
            };
            validate_field(line, &field)?;
            fields.push((line, field));
        }

        let record_length = record_length.ok_or_else(|| err(0, "falta record_length"))?;
        if record_length == 0 {
            return Err(err(0, "record_length debe ser mayor que cero"));
        }
        if fields.is_empty() {
            return Err(err(0, "no hay campos definidos"));
        }

        let mut owner: Vec<Option<&str>> = vec![None; record_length];
        for (line, f) in &fields {
            let end = f.start + f.length - 1;
            if end > record_length {
                let msg = format!("{} termina en {end}, fuera del registro", f.name);
                return Err(err(*line, msg));
            }
            for slot in &mut owner[f.start - 1..end] {
                if let Some(other) = slot {
                    return Err(err(*line, format!("{} se superpone con {other}", f.name)));
                }
                *slot = Some(f.name.as_str());
            }
        }

        Ok(Layout {
            record_length,
            fields: fields.into_iter().map(|(_, f)| f).collect(),
        })
    }

    /// Nombres de los campos, en orden.
    pub fn names(&self) -> Vec<&str> {
        self.fields.iter().map(|f| f.name.as_str()).collect()
    }

    /// Decodifica un registro.
    pub fn decode(&self, record: &[u8]) -> Result<Vec<Value>, FieldError> {
        self.fields
            .iter()
            .map(|f| decode_field(f, record))
            .collect()
    }
}

pub(crate) fn validate_field(line: usize, f: &Field) -> Result<(), LayoutError> {
    if f.start == 0 || f.length == 0 {
        return Err(err(line, "inicio y largo deben ser mayores que cero"));
    }
    if f.scale > 0 && !f.kind.is_numeric() {
        return Err(err(line, "los decimales solo aplican a campos numéricos"));
    }
    match f.kind {
        FieldType::Packed if f.length > 16 => Err(err(line, "COMP-3 admite hasta 16 bytes")),
        FieldType::Zoned if f.length > 38 => Err(err(line, "zoned admite hasta 38 dígitos")),
        FieldType::Binary if ![1, 2, 4, 8].contains(&f.length) => {
            Err(err(line, "binary debe medir 1, 2, 4 u 8 bytes"))
        }
        _ => Ok(()),
    }
}

fn decode_field(f: &Field, record: &[u8]) -> Result<Value, FieldError> {
    let wrap = |source| FieldError {
        field: f.name.clone(),
        source,
    };
    let end = f.start - 1 + f.length;
    let bytes = record.get(f.start - 1..end).ok_or_else(|| {
        wrap(DecodeError::Truncated {
            needed: end,
            available: record.len(),
        })
    })?;
    let blank = bytes.iter().all(|&b| b == ebcdic::SPACE);

    let value = match f.kind {
        FieldType::Char => {
            let text = ebcdic::decode(bytes);
            let text = text.trim_end();
            if text.is_empty() {
                Value::Null
            } else {
                Value::Text(text.to_string())
            }
        }
        FieldType::Hex => Value::Hex(decode::hex(bytes)),
        FieldType::Zoned | FieldType::Packed if blank => Value::Null,
        FieldType::Zoned => Value::Number {
            digits: decode::zoned(bytes).map_err(wrap)?,
            scale: f.scale,
        },
        FieldType::Packed => Value::Number {
            digits: decode::packed(bytes).map_err(wrap)?,
            scale: f.scale,
        },
        FieldType::Binary => Value::Number {
            digits: decode::binary(bytes).map_err(wrap)?,
            scale: f.scale,
        },
    };
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUT: &str = "
        record_length 12
        # nombre  inicio largo tipo   decimales
        codigo    1      4     char
        importe   5      4     packed 2
        cantidad  9      2     binary
        sucursal  11     2     zoned
    ";

    #[test]
    fn parsea_layout() {
        let l = Layout::parse(LAYOUT).unwrap();
        assert_eq!(l.record_length, 12);
        assert_eq!(l.names(), vec!["codigo", "importe", "cantidad", "sucursal"]);
        assert_eq!(l.fields[1].kind, FieldType::Packed);
        assert_eq!(l.fields[1].scale, 2);
    }

    #[test]
    fn decodifica_registro() {
        let l = Layout::parse(LAYOUT).unwrap();
        let mut rec = ebcdic::encode("AB12").unwrap();
        rec.extend([0x00, 0x12, 0x34, 0x5D]); // -123.45
        rec.extend([0x00, 0x07]); // 7
        rec.extend([0xF0, 0xC9]); // 09
        let values = l.decode(&rec).unwrap();
        let text: Vec<String> = values.iter().map(|v| v.to_string()).collect();
        assert_eq!(text, vec!["AB12", "-123.45", "7", "9"]);
    }

    #[test]
    fn blancos_son_nulos() {
        let l = Layout::parse(LAYOUT).unwrap();
        let mut rec = vec![ebcdic::SPACE; 4];
        rec.extend([0x00, 0x00, 0x00, 0x0C, 0x00, 0x00, 0x40, 0x40]);
        let values = l.decode(&rec).unwrap();
        assert_eq!(values[0], Value::Null);
        assert_eq!(values[3], Value::Null);
    }

    #[test]
    fn registro_corto() {
        let l = Layout::parse(LAYOUT).unwrap();
        let e = l.decode(&[0x40; 6]).unwrap_err();
        assert_eq!(e.field, "importe");
        assert!(matches!(
            e.source,
            DecodeError::Truncated {
                needed: 8,
                available: 6
            }
        ));
    }

    #[test]
    fn errores_de_layout() {
        let casos = [
            ("record_length 4\na 1 5 char", "fuera del registro"),
            ("record_length 8\na 1 4 char\nb 3 2 char", "se superpone"),
            ("record_length 8\na 1 3 binary", "2, 4 u 8"),
            ("record_length 8\na 1 4 char 2", "solo aplican"),
            ("record_length 8\na 1 4 float", "tipo desconocido"),
            ("a 1 4 char", "falta record_length"),
        ];
        for (texto, esperado) in casos {
            let e = Layout::parse(texto).unwrap_err().to_string();
            assert!(e.contains(esperado), "{texto:?} -> {e}");
        }
    }
}
