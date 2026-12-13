//! Decodificación de los formatos numéricos de COBOL.

use std::fmt;

/// Error al decodificar un campo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// Un nibble o byte que debería ser un dígito no lo es.
    InvalidDigit(u8),
    /// El nibble de signo no es válido (se esperaba C, D, F, A, B o E).
    InvalidSign(u8),
    /// La longitud no es válida para el tipo.
    InvalidLength(usize),
    /// El registro termina antes que el campo.
    Truncated { needed: usize, available: usize },
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::InvalidDigit(b) => write!(f, "dígito inválido {b:#04x}"),
            DecodeError::InvalidSign(n) => write!(f, "signo inválido {n:#x}"),
            DecodeError::InvalidLength(n) => write!(f, "longitud inválida {n}"),
            DecodeError::Truncated { needed, available } => {
                write!(f, "registro corto: {available} de {needed} bytes")
            }
        }
    }
}

impl std::error::Error for DecodeError {}

/// Valor decodificado de un campo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Null,
    Text(String),
    /// Número exacto: `digits / 10^scale`.
    Number {
        digits: i128,
        scale: u32,
    },
    Hex(String),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Null => Ok(()),
            Value::Text(s) | Value::Hex(s) => f.write_str(s),
            Value::Number { digits, scale } => f.write_str(&format_decimal(*digits, *scale)),
        }
    }
}

/// Formatea un entero con decimales implícitos: (`-12345`, 2) -> `"-123.45"`.
pub fn format_decimal(digits: i128, scale: u32) -> String {
    let sign = if digits < 0 { "-" } else { "" };
    let abs = digits.unsigned_abs().to_string();
    let scale = scale as usize;
    if scale == 0 {
        return format!("{sign}{abs}");
    }
    let padded = format!("{abs:0>width$}", width = scale + 1);
    let (int, frac) = padded.split_at(padded.len() - scale);
    format!("{sign}{int}.{frac}")
}

fn sign_of(nibble: u8) -> Result<i128, DecodeError> {
    match nibble {
        0xC | 0xF | 0xA | 0xE => Ok(1),
        0xD | 0xB => Ok(-1),
        other => Err(DecodeError::InvalidSign(other)),
    }
}

fn digit(nibble: u8, byte: u8) -> Result<i128, DecodeError> {
    if nibble > 9 {
        Err(DecodeError::InvalidDigit(byte))
    } else {
        Ok(i128::from(nibble))
    }
}

/// Decimal empaquetado (COMP-3): dos dígitos por byte y el signo en el último nibble.
///
/// `PIC S9(5)V99 COMP-3` ocupa 4 bytes: `0x01 0x23 0x45 0x6D` = -1234.56
pub fn packed(bytes: &[u8]) -> Result<i128, DecodeError> {
    let (last, rest) = match bytes.split_last() {
        Some(split) if bytes.len() <= 16 => split,
        _ => return Err(DecodeError::InvalidLength(bytes.len())),
    };
    let mut n: i128 = 0;
    for &b in rest {
        n = n * 100 + digit(b >> 4, b)? * 10 + digit(b & 0x0F, b)?;
    }
    n = n * 10 + digit(last >> 4, *last)?;
    Ok(n * sign_of(last & 0x0F)?)
}

/// Decimal zonado (`PIC S9(n)` en DISPLAY): un dígito por byte; la zona del último byte lleva el signo.
///
/// `-123` se graba como `0xF1 0xF2 0xD3`.
pub fn zoned(bytes: &[u8]) -> Result<i128, DecodeError> {
    let (last, rest) = match bytes.split_last() {
        Some(split) if bytes.len() <= 38 => split,
        _ => return Err(DecodeError::InvalidLength(bytes.len())),
    };
    let mut n: i128 = 0;
    for &b in rest {
        if b >> 4 != 0xF {
            return Err(DecodeError::InvalidDigit(b));
        }
        n = n * 10 + digit(b & 0x0F, b)?;
    }
    n = n * 10 + digit(last & 0x0F, *last)?;
    Ok(n * sign_of(last >> 4)?)
}

/// Binario con signo big-endian (`COMP` / `COMP-4`, Natural `I1`/`I2`/`I4`) de 1, 2, 4 u 8 bytes.
pub fn binary(bytes: &[u8]) -> Result<i128, DecodeError> {
    match *bytes {
        [a] => Ok(i128::from(a as i8)),
        [a, b] => Ok(i128::from(i16::from_be_bytes([a, b]))),
        [a, b, c, d] => Ok(i128::from(i32::from_be_bytes([a, b, c, d]))),
        [a, b, c, d, e, f, g, h] => Ok(i128::from(i64::from_be_bytes([a, b, c, d, e, f, g, h]))),
        _ => Err(DecodeError::InvalidLength(bytes.len())),
    }
}

/// Representación hexadecimal (para campos binarios sin formato conocido).
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comp3() {
        assert_eq!(packed(&[0x01, 0x23, 0x45, 0x6D]), Ok(-123456));
        assert_eq!(packed(&[0x12, 0x3C]), Ok(123));
        assert_eq!(packed(&[0x0F]), Ok(0));
        assert_eq!(packed(&[0x12, 0x34]), Err(DecodeError::InvalidSign(4)));
        assert_eq!(packed(&[0x1A, 0x3C]), Err(DecodeError::InvalidDigit(0x1A)));
        assert_eq!(packed(&[]), Err(DecodeError::InvalidLength(0)));
    }

    #[test]
    fn comp3_maximo() {
        // 16 bytes = 31 dígitos, el máximo de COBOL.
        let mut bytes = vec![0x99; 15];
        bytes.push(0x9C);
        assert_eq!(
            packed(&bytes),
            Ok(9_999_999_999_999_999_999_999_999_999_999)
        );
    }

    #[test]
    fn zonado() {
        assert_eq!(zoned(&[0xF1, 0xF2, 0xD3]), Ok(-123));
        assert_eq!(zoned(&[0xF0, 0xF4, 0xF2]), Ok(42));
        assert_eq!(zoned(&[0xF1, 0xC2]), Ok(12));
        assert_eq!(zoned(&[0xF1, 0x42]), Err(DecodeError::InvalidSign(4)));
        assert_eq!(zoned(&[0x40, 0xF2]), Err(DecodeError::InvalidDigit(0x40)));
    }

    #[test]
    fn binario() {
        assert_eq!(binary(&[0xFF, 0xFE]), Ok(-2));
        assert_eq!(binary(&[0xFE]), Ok(-2));
        assert_eq!(binary(&[0x00, 0x00, 0x01, 0x00]), Ok(256));
        assert_eq!(binary(&[0, 0, 0, 0, 0, 0, 0, 7]), Ok(7));
        assert_eq!(binary(&[1, 2, 3]), Err(DecodeError::InvalidLength(3)));
    }

    #[test]
    fn decimales() {
        assert_eq!(format_decimal(-123456, 2), "-1234.56");
        assert_eq!(format_decimal(5, 3), "0.005");
        assert_eq!(format_decimal(-5, 2), "-0.05");
        assert_eq!(format_decimal(42, 0), "42");
    }

    #[test]
    fn hexa() {
        assert_eq!(hex(&[0x00, 0xAB, 0x1F]), "00AB1F");
    }
}
