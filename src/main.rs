use std::error::Error;
use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use mfconv::decode::Value;
use mfconv::layout::Layout;
use mfconv::natural;
use mfconv::output::{Format, RecordWriter};
use mfconv::reader::{Framing, Records};

const USAGE: &str = "\
mfconv - convierte archivos binarios de mainframe a CSV, JSON o JSON Lines

Uso:
  mfconv --layout <archivo> [opciones] <entrada | ->
  mfconv --layout <archivo> --describe [opciones]

El layout puede ser un archivo de layout de mfconv o un programa / data area
Natural (DEFINE DATA). Natural se detecta por la extensión (.NSP, .NSL, .NSA...)
o por el contenido; --natural lo fuerza.

Opciones:
  -l, --layout <archivo>        diseño de registro (obligatorio)
  -f, --format <csv|json|jsonl> formato de salida (por defecto: csv)
  -o, --output <archivo>        archivo de salida (por defecto: stdout)
      --natural                 interpreta el layout como fuente Natural
  -r, --record <nombre>         Natural: estructura de nivel 1 que describe el registro
                                (por defecto: todas las de nivel 1 que no son vistas)
  -d, --describe                exporta el diseño de registro (campo, posiciones,
                                largo, tipo) en lugar de convertir datos
      --rdw                     registros de largo variable con RDW (RECFM=VB)
      --skip-errors             informa y saltea registros inválidos en lugar de terminar
  -h, --help                    muestra esta ayuda
";

struct Args {
    layout: String,
    input: Option<String>,
    output: Option<String>,
    format: Format,
    natural: bool,
    record: Option<String>,
    describe: bool,
    rdw: bool,
    skip_errors: bool,
}

fn next_value(args: &mut impl Iterator<Item = String>, name: &str) -> Result<String, String> {
    match args.next() {
        Some(v) => Ok(v),
        None => Err(format!("falta el valor de {name}")),
    }
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut layout = None;
    let mut input = None;
    let mut output = None;
    let mut format = Format::Csv;
    let mut natural = false;
    let mut record = None;
    let mut describe = false;
    let mut rdw = false;
    let mut skip_errors = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "-l" | "--layout" => layout = Some(next_value(&mut args, "--layout")?),
            "-o" | "--output" => output = Some(next_value(&mut args, "--output")?),
            "-r" | "--record" => record = Some(next_value(&mut args, "--record")?),
            "-f" | "--format" => {
                let f = next_value(&mut args, "--format")?;
                format = match Format::parse(&f) {
                    Some(f) => f,
                    None => return Err(format!("formato desconocido: {f}")),
                };
            }
            "--natural" => natural = true,
            "-d" | "--describe" => describe = true,
            "--rdw" => rdw = true,
            "--skip-errors" => skip_errors = true,
            s if s.starts_with('-') && s != "-" => return Err(format!("opción desconocida: {s}")),
            _ if input.is_none() => input = Some(arg),
            _ => return Err("se indicó más de un archivo de entrada".into()),
        }
    }

    if input.is_none() && !describe {
        return Err("falta el archivo de entrada".into());
    }
    if input.is_some() && describe {
        return Err("--describe no lleva archivo de entrada".into());
    }
    Ok(Some(Args {
        layout: layout.ok_or("falta --layout")?,
        input,
        output,
        format,
        natural,
        record,
        describe,
        rdw,
        skip_errors,
    }))
}

fn open(path: &str) -> Result<File, String> {
    File::open(path).map_err(|e| format!("{path}: {e}"))
}

/// Extensiones de los fuentes Natural (programa, subprograma, LDA, PDA, GDA...).
fn is_natural_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.len() == 3 && e[..2].eq_ignore_ascii_case("ns"))
}

/// Busca una data area de `LOCAL/PARAMETER/GLOBAL USING` en la carpeta del fuente:
/// un archivo cuyo nombre (sin extensión) coincida, sin distinguir mayúsculas.
fn find_data_area(dir: &Path, name: &str) -> Option<String> {
    let mut candidates: Vec<_> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case(name))
        })
        .collect();
    candidates.sort();
    candidates
        .iter()
        .find_map(|p| std::fs::read_to_string(p).ok())
}

fn load_layout(args: &Args) -> Result<Layout, Box<dyn Error>> {
    let text = std::fs::read_to_string(&args.layout)
        .map_err(|e| format!("no se pudo leer {}: {e}", args.layout))?;
    let natural =
        args.natural || is_natural_path(&args.layout) || natural::looks_like_natural(&text);
    if !natural {
        if args.record.is_some() {
            return Err("--record solo aplica a fuentes Natural".into());
        }
        return Ok(Layout::parse(&text)?);
    }
    let dir = Path::new(&args.layout)
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .to_path_buf();
    let resolve = move |name: &str| find_data_area(&dir, name);
    let parsed = natural::parse(&text, args.record.as_deref(), &resolve)?;
    for w in &parsed.warnings {
        eprintln!("aviso: {w}");
    }
    Ok(parsed.layout)
}

fn create_output(args: &Args) -> Result<Box<dyn Write>, Box<dyn Error>> {
    Ok(match &args.output {
        Some(path) => Box::new(BufWriter::new(
            File::create(path).map_err(|e| format!("{path}: {e}"))?,
        )),
        None => Box::new(BufWriter::new(io::stdout().lock())),
    })
}

/// Escribe el diseño de registro: un renglón por campo.
fn describe(args: &Args, layout: &Layout) -> Result<(), Box<dyn Error>> {
    let names = [
        "campo",
        "inicio",
        "fin",
        "largo",
        "tipo",
        "decimales",
        "formato",
    ];
    let names = names.iter().map(|s| s.to_string()).collect();
    let mut writer = RecordWriter::new(create_output(args)?, args.format, names);
    let number = |n: usize| Value::Number {
        digits: n as i128,
        scale: 0,
    };
    for f in &layout.fields {
        writer.write(&[
            Value::Text(f.name.clone()),
            number(f.start),
            number(f.start + f.length - 1),
            number(f.length),
            Value::Text(f.kind.name().to_string()),
            number(f.scale as usize),
            if f.source.is_empty() {
                Value::Null
            } else {
                Value::Text(f.source.clone())
            },
        ])?;
    }
    writer.finish()?;
    eprintln!(
        "{} campos, largo de registro {}",
        layout.fields.len(),
        layout.record_length
    );
    Ok(())
}

fn run(args: Args) -> Result<(), Box<dyn Error>> {
    let layout = load_layout(&args)?;
    if args.describe {
        return describe(&args, &layout);
    }
    let path = args.input.as_deref().unwrap_or("-");

    let input: Box<dyn Read> = if path == "-" {
        Box::new(io::stdin().lock())
    } else {
        Box::new(open(path)?)
    };
    let output = create_output(&args)?;

    let framing = if args.rdw {
        Framing::Rdw
    } else {
        Framing::Fixed(layout.record_length)
    };
    let names = layout.names().into_iter().map(String::from).collect();
    let mut writer = RecordWriter::new(output, args.format, names);

    let (mut ok, mut bad) = (0u64, 0u64);
    for (i, record) in Records::new(input, framing).enumerate() {
        let record = record.map_err(|e| format!("registro {}: {e}", i + 1))?;
        match layout.decode(&record) {
            Ok(values) => {
                writer.write(&values)?;
                ok += 1;
            }
            Err(e) if args.skip_errors => {
                eprintln!("registro {}: {e}", i + 1);
                bad += 1;
            }
            Err(e) => return Err(format!("registro {}: {e}", i + 1).into()),
        }
    }
    writer.finish()?;
    eprintln!("{ok} registros convertidos, {bad} con errores");
    Ok(())
}

fn main() -> ExitCode {
    match parse_args(std::env::args().skip(1)) {
        Ok(None) => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Some(args)) => match run(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("error: {e}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
