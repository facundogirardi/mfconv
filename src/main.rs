use std::error::Error;
use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::process::ExitCode;

use mfconv::layout::Layout;
use mfconv::output::{Format, RecordWriter};
use mfconv::reader::{Framing, Records};

const USAGE: &str = "\
mfconv - convierte archivos binarios de mainframe a CSV o JSON Lines

Uso:
  mfconv --layout <archivo> [opciones] <entrada | ->

Opciones:
  -l, --layout <archivo>   diseño de registro (obligatorio)
  -f, --format <csv|jsonl> formato de salida (por defecto: csv)
  -o, --output <archivo>   archivo de salida (por defecto: stdout)
      --rdw                registros de largo variable con RDW (RECFM=VB)
      --skip-errors        informa y saltea registros inválidos en lugar de terminar
  -h, --help               muestra esta ayuda
";

struct Args {
    layout: String,
    input: String,
    output: Option<String>,
    format: Format,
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
    let mut rdw = false;
    let mut skip_errors = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "-l" | "--layout" => layout = Some(next_value(&mut args, "--layout")?),
            "-o" | "--output" => output = Some(next_value(&mut args, "--output")?),
            "-f" | "--format" => {
                let f = next_value(&mut args, "--format")?;
                format = match Format::parse(&f) {
                    Some(f) => f,
                    None => return Err(format!("formato desconocido: {f}")),
                };
            }
            "--rdw" => rdw = true,
            "--skip-errors" => skip_errors = true,
            s if s.starts_with('-') && s != "-" => return Err(format!("opción desconocida: {s}")),
            _ if input.is_none() => input = Some(arg),
            _ => return Err("se indicó más de un archivo de entrada".into()),
        }
    }

    Ok(Some(Args {
        layout: layout.ok_or("falta --layout")?,
        input: input.ok_or("falta el archivo de entrada")?,
        output,
        format,
        rdw,
        skip_errors,
    }))
}

fn open(path: &str) -> Result<File, String> {
    File::open(path).map_err(|e| format!("{path}: {e}"))
}

fn run(args: Args) -> Result<(), Box<dyn Error>> {
    let layout_text = std::fs::read_to_string(&args.layout)
        .map_err(|e| format!("no se pudo leer {}: {e}", args.layout))?;
    let layout = Layout::parse(&layout_text)?;

    let input: Box<dyn Read> = if args.input == "-" {
        Box::new(io::stdin().lock())
    } else {
        Box::new(open(&args.input)?)
    };
    let output: Box<dyn Write> = match &args.output {
        Some(path) => Box::new(BufWriter::new(File::create(path)?)),
        None => Box::new(BufWriter::new(io::stdout().lock())),
    };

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
