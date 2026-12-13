//! Diseños de registro tomados de programas y data areas de Natural (Software AG).
//!
//! Entiende el bloque `DEFINE DATA` (o el fuente de una LDA/PDA/GDA) y lo
//! convierte en un [`Layout`]:
//!
//! ```text
//! DEFINE DATA LOCAL
//! 1 #CUENTA
//!   2 #NUMERO     (A10)
//!   2 #SALDO      (P11.2)
//!   2 #SUCURSAL   (I2)
//! END-DEFINE
//! ```
//!
//! Formatos: `A`, `U`, `N`, `P`, `I`, `F`, `B`, `L`, `D`, `T` y `C`, con
//! decimales (`N7.2`, `P11,2`) y arrays (`A5/1:10`, grupos `(1:10)`).
//! Los arrays se expanden en un campo por ocurrencia (`#NOMBRE(1)`, `#NOMBRE(2)`...).
//! Como en Natural, cada campo de un grupo con dimensión ocupa un bloque
//! contiguo con todas sus ocurrencias. `REDEFINE` no agrega campos: se toma
//! la definición original.

use crate::layout::{validate_field, Field, FieldType, Layout, LayoutError};

/// Indica si el texto parece un fuente Natural (tiene `DEFINE DATA`).
pub fn looks_like_natural(text: &str) -> bool {
    text.to_ascii_uppercase().contains("DEFINE DATA")
}

/// Resultado de interpretar un fuente Natural.
#[derive(Debug, Clone)]
pub struct NaturalLayout {
    pub layout: Layout,
    /// Avisos que no impiden armar el layout (por ejemplo, una LDA no encontrada).
    pub warnings: Vec<String>,
}

/// Interpreta un programa o data area Natural.
///
/// - `record`: nombre de la estructura de nivel 1 que describe el registro
///   (con o sin `#`). Sin él se toman todas las de nivel 1 que no sean vistas.
/// - `resolve`: devuelve el fuente de una data area por nombre, para
///   `LOCAL/PARAMETER/GLOBAL USING`.
pub fn parse(
    text: &str,
    record: Option<&str>,
    resolve: &dyn Fn(&str) -> Option<String>,
) -> Result<NaturalLayout, LayoutError> {
    let mut p = Parser {
        nodes: Vec::new(),
        roots: Vec::new(),
        stack: Vec::new(),
        warnings: Vec::new(),
        resolve,
    };
    p.source(text, "", 0)?;
    let selected = p.select(record)?;

    let mut fields = Vec::new();
    let mut pos = 0;
    for id in selected {
        p.flatten(id, &[], None, &mut fields, &mut pos)?;
    }
    if fields.is_empty() {
        return Err(err(0, "no hay campos definidos"));
    }
    Ok(NaturalLayout {
        layout: Layout {
            record_length: pos,
            fields,
        },
        warnings: p.warnings,
    })
}

fn err(line: usize, message: impl Into<String>) -> LayoutError {
    LayoutError {
        line,
        message: message.into(),
    }
}

/// Dimensiones de un array: cantidad de ocurrencias por dimensión, o el texto
/// original si alguna es variable (`1:#N`, `*`).
type Dims = Result<Vec<usize>, String>;

#[derive(Debug, Clone)]
struct Format {
    letter: char,
    length: usize,
    decimals: usize,
    text: String,
}

#[derive(Debug, Clone)]
enum Kind {
    Group(Dims),
    Elementary {
        format: Format,
        dims: Dims,
        dynamic: bool,
    },
    View(String),
    Redefine,
}

#[derive(Debug, Clone)]
struct Node {
    level: u32,
    name: String,
    line: usize,
    /// Data area de la que viene (vacío si es el fuente principal).
    origin: String,
    kind: Kind,
    children: Vec<usize>,
}

struct Parser<'a> {
    nodes: Vec<Node>,
    roots: Vec<usize>,
    stack: Vec<usize>,
    warnings: Vec<String>,
    resolve: &'a dyn Fn(&str) -> Option<String>,
}

const SCOPES: [&str; 6] = [
    "LOCAL",
    "PARAMETER",
    "GLOBAL",
    "INDEPENDENT",
    "CONTEXT",
    "OBJECT",
];

/// Saca la primera palabra de `s` si es `word` (sin distinguir mayúsculas).
fn strip_word<'s>(s: &'s str, word: &str) -> Option<&'s str> {
    let head = s.get(..word.len())?;
    let tail = &s[word.len()..];
    if head.eq_ignore_ascii_case(word) && (tail.is_empty() || tail.starts_with(char::is_whitespace))
    {
        Some(tail.trim_start())
    } else {
        None
    }
}

/// Error con la ubicación: línea del fuente principal o de una data area incluida.
fn located(origin: &str, line: usize, message: String) -> LayoutError {
    if origin.is_empty() {
        err(line, message)
    } else {
        err(0, format!("{origin}, línea {line}: {message}"))
    }
}

impl Parser<'_> {
    fn source(&mut self, src: &str, origin: &str, depth: usize) -> Result<(), LayoutError> {
        for (line, text) in clean(src) {
            let mut text = text.as_str();
            if let Some(rest) = strip_word(text, "DEFINE").and_then(|r| strip_word(r, "DATA")) {
                text = rest;
            }
            if strip_word(text, "END-DEFINE").is_some() {
                return Ok(());
            }
            if let Some((scope, rest)) = SCOPES
                .iter()
                .find_map(|s| strip_word(text, s).map(|r| (*s, r)))
            {
                self.stack.clear();
                if let Some(rest) = strip_word(rest, "USING") {
                    let name = rest.split_whitespace().next().unwrap_or("").to_uppercase();
                    self.using(scope, &name, origin, line, depth)?;
                    continue;
                }
                text = rest;
            }
            if !text.is_empty() {
                self.entry(text, origin, line)?;
            }
        }
        Ok(())
    }

    fn using(
        &mut self,
        scope: &str,
        name: &str,
        origin: &str,
        line: usize,
        depth: usize,
    ) -> Result<(), LayoutError> {
        if depth >= 10 {
            return Err(located(
                origin,
                line,
                format!("{name}: demasiados USING anidados"),
            ));
        }
        match (self.resolve)(name) {
            Some(text) => {
                self.source(&text, name, depth + 1)?;
                self.stack.clear();
            }
            None => self.warnings.push(format!(
                "no se encontró la data area {name} ({scope} USING); sus campos no se incluyen"
            )),
        }
        Ok(())
    }

    fn entry(&mut self, text: &str, origin: &str, line: usize) -> Result<(), LayoutError> {
        let fail = |m: String| located(origin, line, m);
        let mut parts = text.splitn(3, char::is_whitespace);
        let level = parts.next().unwrap_or("");
        let level: u32 = match level.parse() {
            Ok(n) if (1..=99).contains(&n) => n,
            _ => return Err(fail(format!("se esperaba un número de nivel: {text}"))),
        };
        let name = parts.next().unwrap_or("").trim().to_uppercase();
        if name.is_empty() {
            return Err(fail("falta el nombre del campo".into()));
        }
        let rest = parts.next().unwrap_or("").trim();

        let kind = if name == "REDEFINE" {
            Kind::Redefine
        } else if let Some(view) = strip_word(rest, "VIEW") {
            let view = strip_word(view, "OF").unwrap_or(view);
            Kind::View(view.split_whitespace().next().unwrap_or("").to_uppercase())
        } else if let Some(inner) = rest.strip_prefix('(') {
            let Some(end) = inner.find(')') else {
                return Err(fail(format!("{name}: falta el paréntesis de cierre")));
            };
            let (inner, after) = (inner[..end].trim(), &inner[end + 1..]);
            let dynamic = after.to_ascii_uppercase().contains("DYNAMIC");
            if let Some((format, dims)) = parse_format(inner) {
                Kind::Elementary {
                    format,
                    dims,
                    dynamic,
                }
            } else if let Some(dims) = parse_dims(inner) {
                Kind::Group(dims)
            } else {
                return Err(fail(format!("{name}: formato no reconocido: ({inner})")));
            }
        } else {
            listing(rest).unwrap_or(Kind::Group(Ok(Vec::new())))
        };

        let id = self.nodes.len();
        self.nodes.push(Node {
            level,
            name,
            line,
            origin: origin.to_string(),
            kind,
            children: Vec::new(),
        });

        while let Some(&top) = self.stack.last() {
            if self.nodes[top].level >= level {
                self.stack.pop();
            } else {
                break;
            }
        }
        match self.stack.last() {
            None if level == 1 => self.roots.push(id),
            None => {
                let name = &self.nodes[id].name;
                return Err(fail(format!(
                    "{name} (nivel {level}) no tiene un grupo de nivel 1 que lo contenga"
                )));
            }
            Some(&parent) => {
                if let Kind::Elementary { .. } = self.nodes[parent].kind {
                    let (child, parent) = (&self.nodes[id].name, &self.nodes[parent].name);
                    return Err(fail(format!(
                        "{child} queda debajo de {parent}, que no es un grupo"
                    )));
                }
                self.nodes[parent].children.push(id);
            }
        }
        self.stack.push(id);
        Ok(())
    }

    fn select(&self, record: Option<&str>) -> Result<Vec<usize>, LayoutError> {
        let candidates: Vec<usize> = self
            .roots
            .iter()
            .copied()
            .filter(|&id| !matches!(self.nodes[id].kind, Kind::Redefine))
            .collect();
        let norm = |s: &str| s.trim_start_matches('#').to_ascii_uppercase();
        match record {
            Some(wanted) => {
                let wanted = norm(wanted);
                match candidates
                    .iter()
                    .find(|&&id| norm(&self.nodes[id].name) == wanted)
                {
                    Some(&id) => Ok(vec![id]),
                    None => {
                        let names: Vec<&str> = candidates
                            .iter()
                            .map(|&id| self.nodes[id].name.as_str())
                            .collect();
                        Err(err(
                            0,
                            format!(
                                "no hay una estructura de nivel 1 llamada {wanted}; disponibles: {}",
                                names.join(", ")
                            ),
                        ))
                    }
                }
            }
            None => Ok(candidates
                .into_iter()
                .filter(|&id| !matches!(self.nodes[id].kind, Kind::View(_)))
                .collect()),
        }
    }

    fn flatten(
        &self,
        id: usize,
        outer: &[usize],
        view: Option<&str>,
        out: &mut Vec<Field>,
        pos: &mut usize,
    ) -> Result<(), LayoutError> {
        let node = &self.nodes[id];
        let fail = |m: String| located(&node.origin, node.line, m);
        let dims_of = |dims: &Dims| -> Result<Vec<usize>, LayoutError> {
            match dims {
                Ok(d) => Ok(outer.iter().chain(d).copied().collect()),
                Err(spec) => Err(fail(format!(
                    "{}: la dimensión ({spec}) no es fija, no se puede calcular la posición",
                    node.name
                ))),
            }
        };
        match &node.kind {
            Kind::Redefine => Ok(()),
            Kind::View(ddm) => {
                for &c in &node.children {
                    self.flatten(c, outer, Some(ddm), out, pos)?;
                }
                Ok(())
            }
            Kind::Group(dims) => {
                if node.children.is_empty() {
                    return Err(fail(match view {
                        Some(ddm) => format!(
                            "{}: el formato está en el DDM {ddm}; indicalo en la vista, por ejemplo {} (A10)",
                            node.name, node.name
                        ),
                        None => format!("{}: no tiene formato ni campos", node.name),
                    }));
                }
                let dims = dims_of(dims)?;
                for &c in &node.children {
                    self.flatten(c, &dims, view, out, pos)?;
                }
                Ok(())
            }
            Kind::Elementary {
                format,
                dims,
                dynamic,
            } => {
                if *dynamic || (format.letter == 'A' || format.letter == 'U') && format.length == 0
                {
                    return Err(fail(format!(
                        "{} ({}) es DYNAMIC: no tiene largo fijo; elegí otra estructura con --record",
                        node.name, format.text
                    )));
                }
                let (kind, length, scale) = physical(format)
                    .map_err(|m| fail(format!("{} ({}): {m}", node.name, format.text)))?;
                let dims = dims_of(dims)?;
                for index in combinations(&dims) {
                    let name = if index.is_empty() {
                        node.name.clone()
                    } else {
                        let idx: Vec<String> = index.iter().map(|i| i.to_string()).collect();
                        format!("{}({})", node.name, idx.join(","))
                    };
                    let field = Field {
                        name,
                        start: *pos + 1,
                        length,
                        kind,
                        scale,
                        source: format.text.clone(),
                    };
                    validate_field(node.line, &field).map_err(|e| fail(e.message))?;
                    *pos += length;
                    out.push(field);
                }
                Ok(())
            }
        }
    }
}

/// Todas las combinaciones de índices (1-based) de las dimensiones, en orden.
fn combinations(dims: &[usize]) -> Vec<Vec<usize>> {
    let mut all = vec![Vec::new()];
    for &d in dims {
        all = all
            .into_iter()
            .flat_map(|prefix| {
                (1..=d).map(move |i| {
                    let mut v = prefix.clone();
                    v.push(i);
                    v
                })
            })
            .collect();
    }
    all
}

/// Tipo, largo en bytes y decimales de un formato Natural.
fn physical(f: &Format) -> Result<(FieldType, usize, u32), String> {
    let (n, dec) = (f.length, f.decimals);
    let digits = n + dec;
    let numeric = |ok: bool| {
        if ok {
            Ok(())
        } else {
            Err("admite de 1 a 29 dígitos".to_string())
        }
    };
    let scale = dec as u32;
    Ok(match f.letter {
        'A' => (FieldType::Char, n, 0),
        'U' => (FieldType::Hex, n * 2, 0),
        'N' => {
            numeric((1..=29).contains(&digits))?;
            (FieldType::Zoned, digits, scale)
        }
        'P' => {
            numeric((1..=29).contains(&digits))?;
            (FieldType::Packed, digits / 2 + 1, scale)
        }
        'I' if [1, 2, 4].contains(&n) => (FieldType::Binary, n, 0),
        'I' => return Err("I debe ser 1, 2 o 4".into()),
        'F' if [4, 8].contains(&n) => (FieldType::Hex, n, 0),
        'F' => return Err("F debe ser 4 u 8".into()),
        'B' if n > 0 => (FieldType::Hex, n, 0),
        'B' => return Err("falta el largo".into()),
        'L' => (FieldType::Hex, 1, 0),
        // D y T se guardan como empaquetados P6 (días) y P12 (décimas de segundo).
        'D' => (FieldType::Packed, 4, 0),
        'T' => (FieldType::Packed, 7, 0),
        'C' => (FieldType::Hex, 2, 0),
        other => return Err(format!("formato {other} no soportado")),
    })
}

/// `A10`, `N7.2`, `P11,2`, `L`, `A5/1:10`...
fn parse_format(s: &str) -> Option<(Format, Dims)> {
    let mut chars = s.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    if !"AUNPIFBLDTC".contains(letter) {
        return None;
    }
    let rest = chars.as_str();
    let (size, dims) = match rest.split_once('/') {
        Some((size, dims)) => (size.trim(), Some(dims.trim())),
        None => (rest.trim(), None),
    };
    let (length, decimals) = match size.split_once(['.', ',']) {
        Some((a, b)) => (a.trim(), b.trim()),
        None => (size, ""),
    };
    let number = |t: &str| -> Option<usize> {
        if t.is_empty() {
            Some(0)
        } else if t.bytes().all(|b| b.is_ascii_digit()) {
            t.parse().ok()
        } else {
            None
        }
    };
    let mut text = format!("{letter}{size}").replace(',', ".");
    if let Some(d) = dims {
        text = format!("{text}/{d}");
    }
    let format = Format {
        letter,
        length: number(length)?,
        decimals: number(decimals)?,
        text,
    };
    let dims = match dims {
        Some(d) => parse_dims(d)?,
        None => Ok(Vec::new()),
    };
    Some((format, dims))
}

/// `10`, `1:10`, `1:5,1:3`, o variables (`1:#N`, `*`).
fn parse_dims(s: &str) -> Option<Dims> {
    let mut counts = Vec::new();
    let mut variable = false;
    for part in s.split(',') {
        let part = part.trim();
        let ok_token = |t: &str| {
            !t.is_empty()
                && t.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "#*+-_".contains(c))
        };
        let (lo, hi) = match part.split_once(':') {
            Some((lo, hi)) => (lo.trim(), hi.trim()),
            // sin ":" solo vale un número o "*"
            None if part == "*" || part.bytes().all(|b| b.is_ascii_digit()) => ("1", part),
            None => return None,
        };
        if !ok_token(lo) || !ok_token(hi) {
            return None;
        }
        match (lo.parse::<usize>(), hi.parse::<usize>()) {
            (Ok(a), Ok(b)) if b >= a => counts.push(b - a + 1),
            (Ok(_), Ok(_)) => return None,
            _ => variable = true,
        }
    }
    if counts.is_empty() && !variable {
        return None;
    }
    Some(if variable {
        Err(s.trim().to_string())
    } else {
        Ok(counts)
    })
}

/// Formato de listado del editor de data areas: `N 10`, `P 11.2`, `A 5 (1:10)`.
fn listing(rest: &str) -> Option<Kind> {
    let (spec, dims) = match rest.find('(') {
        Some(i) => {
            let inner = rest[i + 1..].split(')').next()?;
            (&rest[..i], parse_dims(inner)?)
        }
        None => (rest, Ok(Vec::new())),
    };
    let compact: String = spec.split_whitespace().collect();
    if compact.is_empty() {
        return None;
    }
    let (format, _) = parse_format(&compact)?;
    Some(Kind::Elementary {
        format,
        dims,
        dynamic: false,
    })
}

/// Quita comentarios (`*` en columna 1, `**`, `/*`) y bloques `INIT`/`CONST <...>`,
/// que pueden ocupar varias líneas. Devuelve (número de línea, texto).
fn clean(src: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    for (i, raw) in src.lines().enumerate() {
        if raw.starts_with('*') || raw.trim_start().starts_with("**") {
            continue;
        }
        let mut text = String::new();
        let mut quote = None;
        let mut chars = raw.chars().peekable();
        while let Some(c) = chars.next() {
            if let Some(q) = quote {
                if c == q {
                    quote = None;
                }
                if depth == 0 {
                    text.push(c);
                }
                continue;
            }
            match c {
                '\'' | '"' => quote = Some(c),
                '/' if chars.peek() == Some(&'*') => break,
                '<' => {
                    depth += 1;
                    continue;
                }
                '>' if depth > 0 => {
                    depth -= 1;
                    continue;
                }
                _ => {}
            }
            if depth == 0 {
                text.push(c);
            }
        }
        let text = text.trim();
        if !text.is_empty() {
            out.push((i + 1, text.to_string()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> Option<String> {
        None
    }

    fn fields(l: &Layout) -> Vec<(String, usize, usize, FieldType, u32)> {
        l.fields
            .iter()
            .map(|f| (f.name.clone(), f.start, f.length, f.kind, f.scale))
            .collect()
    }

    const CUENTA: &str = "
* Maestro de cuentas
DEFINE DATA LOCAL
1 #CUENTA
  2 #NUMERO     (A10)
  2 #TITULAR    (A25)
  2 #SALDO      (P11.2)   /* importe con 2 decimales
  2 #FECHA-ALTA (N8)
  2 #SUCURSAL   (I2)
END-DEFINE
";

    #[test]
    fn programa_simple() {
        let r = parse(CUENTA, None, &none).unwrap();
        assert_eq!(r.layout.record_length, 52);
        assert_eq!(
            fields(&r.layout),
            vec![
                ("#NUMERO".into(), 1, 10, FieldType::Char, 0),
                ("#TITULAR".into(), 11, 25, FieldType::Char, 0),
                ("#SALDO".into(), 36, 7, FieldType::Packed, 2),
                ("#FECHA-ALTA".into(), 43, 8, FieldType::Zoned, 0),
                ("#SUCURSAL".into(), 51, 2, FieldType::Binary, 0),
            ]
        );
        assert_eq!(r.layout.fields[2].source, "P11.2");
    }

    #[test]
    fn arrays_y_redefine() {
        let src = "
DEFINE DATA LOCAL
1 #REG
  2 #COD        (A2)
  2 #CUENTAS    (1:2)
    3 #NRO      (A3)
    3 #TIPO     (N1)
  2 #MOV        (N3,2/1:2)
  2 REDEFINE #COD
    3 #C1       (A1)
1 #I            (I4) INIT <0>
END-DEFINE
";
        let r = parse(src, Some("reg"), &none).unwrap();
        let names: Vec<&str> = r.layout.names();
        assert_eq!(
            names,
            vec!["#COD", "#NRO(1)", "#NRO(2)", "#TIPO(1)", "#TIPO(2)", "#MOV(1)", "#MOV(2)"]
        );
        assert_eq!(r.layout.fields[3].start, 9);
        assert_eq!(r.layout.fields[6].start, 16);
        assert_eq!(r.layout.fields[6].scale, 2);
        assert_eq!(r.layout.record_length, 20);
    }

    #[test]
    fn sin_record_toma_todo_menos_vistas() {
        let src = "
DEFINE DATA
PARAMETER
1 #P-FECHA (A8)
LOCAL
1 CLI VIEW OF CLIENTES
  2 NUMERO
1 #FLAG (L)
1 #FECHA (D)
1 #INIT (A20/1:2) INIT <'uno',
                        'dos'>
END-DEFINE
";
        let r = parse(src, None, &none).unwrap();
        assert_eq!(
            r.layout.names(),
            vec!["#P-FECHA", "#FLAG", "#FECHA", "#INIT(1)", "#INIT(2)"]
        );
        assert_eq!(r.layout.record_length, 8 + 1 + 4 + 40);
        let e = parse(src, Some("CLI"), &none).unwrap_err().to_string();
        assert!(e.contains("DDM CLIENTES"), "{e}");
    }

    #[test]
    fn using_y_listado() {
        let lda = "1 #CLI\n  2 #NUMERO   N 10\n  2 #SALDO    P 11.2\n";
        let resolve = |name: &str| (name == "CLIL001").then(|| lda.to_string());
        let src = "DEFINE DATA\nLOCAL USING CLIL001\nLOCAL USING NOEXISTE\nEND-DEFINE";
        let r = parse(src, None, &resolve).unwrap();
        assert_eq!(r.layout.names(), vec!["#NUMERO", "#SALDO"]);
        assert_eq!(r.layout.record_length, 17);
        assert_eq!(r.warnings.len(), 1);
        assert!(r.warnings[0].contains("NOEXISTE"));
    }

    #[test]
    fn errores() {
        let casos = [
            ("1 #M (A) DYNAMIC", "DYNAMIC"),
            ("1 #T (1:#N)\n2 #X (A1)", "no es fija"),
            ("1 #X (Z5)", "no reconocido"),
            ("2 #X (A1)", "nivel 1"),
            ("1 #X (I3)", "1, 2 o 4"),
            ("1 #X (A5)\n2 #Y (A1)", "no es un grupo"),
            ("1 #A (A1)", "llamada B"),
        ];
        for (src, esperado) in casos {
            let record = (esperado == "llamada B").then_some("B");
            let e = parse(src, record, &none).unwrap_err().to_string();
            assert!(e.contains(esperado), "{src:?} -> {e}");
        }
    }

    #[test]
    fn deteccion() {
        assert!(looks_like_natural("define data local\nend-define"));
        assert!(!looks_like_natural("record_length 10\na 1 10 char"));
    }
}
