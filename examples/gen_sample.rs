//! Genera `samples/cuentas.dat`, un archivo EBCDIC de ejemplo para `samples/cuentas.layout`.
//!
//!     cargo run --example gen_sample

use mfconv::ebcdic;

fn record(cuenta: &str, titular: &str, saldo: [u8; 7], fecha: &str, sucursal: i16) -> Vec<u8> {
    let text = format!("{cuenta:<10}{titular:<25}");
    let mut r = ebcdic::encode(&text).expect("Latin-1");
    r.extend_from_slice(&saldo);
    r.extend(ebcdic::encode(fecha).expect("dígitos"));
    r.extend(sucursal.to_be_bytes());
    r
}

fn main() -> std::io::Result<()> {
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
    std::fs::write("samples/cuentas.dat", &data)?;
    let n = data.len();
    println!("samples/cuentas.dat: {n} bytes, {} registros", n / 52);
    Ok(())
}
