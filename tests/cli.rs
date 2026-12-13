use std::path::PathBuf;
use std::process::{Command, Output};

use mfconv::ebcdic;

fn record(cuenta: &str, titular: &str, saldo: [u8; 7], fecha: &str, sucursal: i16) -> Vec<u8> {
    let text = format!("{cuenta:<10}{titular:<25}");
    let mut r = ebcdic::encode(&text).unwrap();
    r.extend_from_slice(&saldo);
    r.extend(ebcdic::encode(fecha).unwrap());
    r.extend(sucursal.to_be_bytes());
    r
}

fn sample() -> Vec<u8> {
    let mut data = Vec::new();
    data.extend(record(
        "0000012345",
        "Núñez, Ana",
        [0x00, 0x00, 0x12, 0x34, 0x56, 0x78, 0x9C],
        "20190315",
        101,
    ));
    data.extend(record(
        "0000067890",
        "O'Brien \"Tito\"",
        [0x00, 0x00, 0x00, 0x00, 0x04, 0x25, 0x0D],
        "20250101",
        7,
    ));
    data.extend(record(
        "0000099999",
        "Pérez Juan",
        [0x40; 7],
        "00000000",
        -1,
    ));
    data
}

const LAYOUT: &str = "samples/cuentas.layout";

fn write_temp(name: &str, data: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir();
    let dir = dir.join(format!("mfconv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, data).unwrap();
    path
}

fn mfconv(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mfconv"))
        .args(args)
        .output()
        .unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn convierte_a_csv() {
    let input = write_temp("csv.dat", &sample());
    let out = mfconv(&["--layout", LAYOUT, input.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        String::from_utf8(out.stdout.clone()).unwrap(),
        "cuenta,titular,saldo,fecha_alta,sucursal\n\
         0000012345,\"Núñez, Ana\",1234567.89,20190315,101\n\
         0000067890,\"O'Brien \"\"Tito\"\"\",-42.50,20250101,7\n\
         0000099999,Pérez Juan,,0,-1\n"
    );
    let err = stderr(&out);
    assert!(err.contains("3 registros convertidos, 0 con errores"));
}

#[test]
fn convierte_a_jsonl() {
    let input = write_temp("json.dat", &sample());
    let path = input.to_str().unwrap();
    let out = mfconv(&["-l", LAYOUT, "-f", "jsonl", path]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[1].contains("\"saldo\":-42.50"), "{}", lines[1]);
    assert!(lines[2].contains("\"saldo\":null"), "{}", lines[2]);
}

#[test]
fn registro_invalido() {
    let mut data = sample();
    data[35 + 6] = 0x01; // signo COMP-3 inválido en el primer registro
    let input = write_temp("bad.dat", &data);
    let path = input.to_str().unwrap();

    let out = mfconv(&["--layout", LAYOUT, path]);
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(err.contains("registro 1: campo saldo"), "{err}");

    let out = mfconv(&["--layout", LAYOUT, "--skip-errors", path]);
    assert!(out.status.success());
    let err = stderr(&out);
    assert!(
        err.contains("2 registros convertidos, 1 con errores"),
        "{err}"
    );
}

#[test]
fn argumentos_invalidos() {
    let out = mfconv(&["--layout"]);
    assert_eq!(out.status.code(), Some(2));
    let out = mfconv(&["--zzz"]);
    assert_eq!(out.status.code(), Some(2));
}

const NATURAL: &str = "samples/CUENTAS.NSP";

#[test]
fn layout_natural() {
    let input = write_temp("nat.dat", &sample());
    let path = input.to_str().unwrap();
    let out = mfconv(&["-l", NATURAL, "--record", "#CUENTA", path]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        String::from_utf8(out.stdout.clone()).unwrap(),
        "#NUMERO,#TITULAR,#SALDO,#FECHA-ALTA,#SUCURSAL\n\
         0000012345,\"Núñez, Ana\",1234567.89,20190315,101\n\
         0000067890,\"O'Brien \"\"Tito\"\"\",-42.50,20250101,7\n\
         0000099999,Pérez Juan,,0,-1\n"
    );
}

#[test]
fn describe_natural() {
    let out = mfconv(&["-l", NATURAL, "-r", "cuenta", "--describe"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        String::from_utf8(out.stdout.clone()).unwrap(),
        "campo,inicio,fin,largo,tipo,decimales,formato\n\
         #NUMERO,1,10,10,char,0,A10\n\
         #TITULAR,11,35,25,char,0,A25\n\
         #SALDO,36,42,7,packed,2,P11.2\n\
         #FECHA-ALTA,43,50,8,zoned,0,N8\n\
         #SUCURSAL,51,52,2,binary,0,I2\n"
    );
    assert!(stderr(&out).contains("5 campos, largo de registro 52"));

    // la LDA de LOCAL USING se busca en la misma carpeta
    let out = mfconv(&["-l", NATURAL, "-r", "CONTADORES", "-d", "-f", "json"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.starts_with("[\n{\"campo\":\"#LEIDOS\""), "{text}");
    assert!(
        text.contains("{\"campo\":\"#POR-SUC(3)\",\"inicio\":15,\"fin\":19"),
        "{text}"
    );
    assert!(text.ends_with("}\n]\n"), "{text}");
}

#[test]
fn natural_con_dynamic() {
    // sin --record se toman todas las estructuras, y #MENSAJE no tiene largo fijo
    let out = mfconv(&["-l", NATURAL, "--describe"]);
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(err.contains("#MENSAJE") && err.contains("DYNAMIC"), "{err}");
}

#[test]
fn describe_layout_propio() {
    let out = mfconv(&["-l", LAYOUT, "-d", "-f", "jsonl"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(text.lines().count(), 5);
    assert!(text.contains("{\"campo\":\"saldo\",\"inicio\":36,\"fin\":42,\"largo\":7,\"tipo\":\"packed\",\"decimales\":2,\"formato\":null}"), "{text}");
}
