//! Escritura de registros en CSV o JSON Lines.

use std::fmt::Write as _;
use std::io::{self, Write};

use crate::decode::{format_decimal, Value};

/// Formato de salida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Csv,
    Jsonl,
}

impl Format {
    pub fn parse(s: &str) -> Option<Format> {
        match s.to_ascii_lowercase().as_str() {
            "csv" => Some(Format::Csv),
            "jsonl" | "ndjson" | "json" => Some(Format::Jsonl),
            _ => None,
        }
    }
}

/// Escribe registros con los nombres de campo del layout.
pub struct RecordWriter<W: Write> {
    out: W,
    format: Format,
    names: Vec<String>,
    header_written: bool,
}

impl<W: Write> RecordWriter<W> {
    pub fn new(out: W, format: Format, names: Vec<String>) -> Self {
        RecordWriter {
            out,
            format,
            names,
            header_written: false,
        }
    }

    pub fn write(&mut self, values: &[Value]) -> io::Result<()> {
        match self.format {
            Format::Csv => self.write_csv(values),
            Format::Jsonl => self.write_jsonl(values),
        }
    }

    pub fn finish(mut self) -> io::Result<W> {
        self.out.flush()?;
        Ok(self.out)
    }

    fn write_csv(&mut self, values: &[Value]) -> io::Result<()> {
        if !self.header_written {
            let header: Vec<String> = self.names.iter().map(|n| csv_field(n)).collect();
            writeln!(self.out, "{}", header.join(","))?;
            self.header_written = true;
        }
        let row: Vec<String> = values.iter().map(|v| csv_field(&v.to_string())).collect();
        writeln!(self.out, "{}", row.join(","))
    }

    fn write_jsonl(&mut self, values: &[Value]) -> io::Result<()> {
        let mut line = String::from("{");
        for (i, (name, value)) in self.names.iter().zip(values).enumerate() {
            if i > 0 {
                line.push(',');
            }
            json_string(&mut line, name);
            line.push(':');
            match value {
                Value::Null => line.push_str("null"),
                Value::Number { digits, scale } => line.push_str(&format_decimal(*digits, *scale)),
                Value::Text(s) | Value::Hex(s) => json_string(&mut line, s),
            }
        }
        line.push('}');
        writeln!(self.out, "{line}")
    }
}

/// Escapa un campo CSV según RFC 4180.
fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Agrega `s` como string JSON (con comillas y escapes).
fn json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 || (0x7F..=0x9F).contains(&u32::from(c)) => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valores() -> Vec<Value> {
        vec![
            Value::Text("Núñez, \"Pepe\"".into()),
            Value::Number {
                digits: -12345,
                scale: 2,
            },
            Value::Null,
        ]
    }

    fn nombres() -> Vec<String> {
        vec!["titular".into(), "saldo".into(), "obs".into()]
    }

    #[test]
    fn csv() {
        let mut w = RecordWriter::new(Vec::new(), Format::Csv, nombres());
        w.write(&valores()).unwrap();
        let out = String::from_utf8(w.finish().unwrap()).unwrap();
        assert_eq!(out, "titular,saldo,obs\n\"Núñez, \"\"Pepe\"\"\",-123.45,\n");
    }

    #[test]
    fn jsonl() {
        let mut w = RecordWriter::new(Vec::new(), Format::Jsonl, nombres());
        w.write(&valores()).unwrap();
        let out = String::from_utf8(w.finish().unwrap()).unwrap();
        assert_eq!(
            out,
            "{\"titular\":\"Núñez, \\\"Pepe\\\"\",\"saldo\":-123.45,\"obs\":null}\n"
        );
    }

    #[test]
    fn escapa_controles() {
        let mut s = String::new();
        json_string(&mut s, "a\u{1}b\u{85}");
        assert_eq!(s, "\"a\\u0001b\\u0085\"");
    }
}
