# mfconv

[![CI](https://github.com/facundogirardi/mfconv/actions/workflows/ci.yml/badge.svg)](https://github.com/facundogirardi/mfconv/actions/workflows/ci.yml)
![Rust](https://img.shields.io/badge/Rust-stable-000000?logo=rust)
![Dependencias](https://img.shields.io/badge/dependencias-0-brightgreen)

CLI en **Rust** que convierte archivos **binarios de mainframe** a **CSV** o **JSON Lines**, a partir del diseño de registro.

Cuando un archivo baja del mainframe en modo binario, no se puede abrir con nada: el texto está en **EBCDIC**, los importes en **COMP-3** (decimal empaquetado) y los contadores en binario big-endian. `mfconv` lo decodifica campo por campo con precisión exacta y sin dependencias externas.

```
$ mfconv --layout samples/cuentas.layout samples/cuentas.dat
cuenta,titular,saldo,fecha_alta,sucursal
0000012345,"Núñez, Ana",1234567.89,20190315,101
0000067890,"O'Brien ""Tito""",-42.50,20250101,7
0000099999,Pérez Juan,,0,-1
3 registros convertidos, 0 con errores
```

## Objetivo

- Poder **leer archivos binarios de mainframe** (EBCDIC, COMP-3, binarios big-endian) y llevarlos a CSV o JSON Lines con precisión exacta.
- Hacerlo con un binario chico, rápido y sin dependencias, escrito en Rust.

## Qué soporta

| Tipo | COBOL | Ejemplo en bytes | Resultado |
|---|---|---|---|
| `char` | `PIC X(n)` | `C8 D6 D3 C1` (EBCDIC CP037) | `HOLA` |
| `packed` | `PIC S9(n)V99 COMP-3` | `01 23 45 6D` | `-1234.56` |
| `zoned` | `PIC S9(n)` DISPLAY | `F1 F2 D3` | `-123` |
| `binary` | `PIC S9(4) COMP` (2, 4 u 8 bytes) | `FF FE` | `-2` |
| `hex` | cualquier cosa | `00 AB` | `00AB` |

- Registros de **largo fijo** (RECFM=FB) o **variable con RDW** (RECFM=VB, `--rdw`)
- **Precisión exacta**: los importes se manejan como enteros de 128 bits con escala, nunca como `float`
- Campos numéricos en blanco (`0x40`) → `null`
- Errores con el número de registro y el campo; `--skip-errors` para informar y seguir
- Lectura y escritura en *streaming*: procesa archivos de varios GB con memoria constante

## Layout

Un archivo de texto con un campo por línea. Las posiciones son 1-based, igual que en el diseño de registro del copybook:

```text
# Maestro de cuentas (RECFM=FB, LRECL=52)
record_length 52

# nombre      inicio  largo  tipo    decimales
cuenta        1       10     char
titular       11      25     char
saldo         36      7      packed  2      # PIC S9(11)V99 COMP-3
fecha_alta    43      8      zoned
sucursal      51      2      binary          # PIC S9(4) COMP
```

Al cargarlo se valida que los campos no se superpongan, que entren en el registro y que el largo sea válido para el tipo (COMP-3 hasta 16 bytes, binario de 2, 4 u 8).

## Uso

```
mfconv --layout <archivo> [opciones] <entrada | ->

  -l, --layout <archivo>   diseño de registro (obligatorio)
  -f, --format <csv|jsonl> formato de salida (por defecto: csv)
  -o, --output <archivo>   archivo de salida (por defecto: stdout)
      --rdw                registros de largo variable con RDW (RECFM=VB)
      --skip-errors        informa y saltea registros inválidos
```

```bash
cargo install --git https://github.com/facundogirardi/mfconv

# generar el archivo de ejemplo y convertirlo
cargo run --example gen_sample
mfconv -l samples/cuentas.layout -f jsonl samples/cuentas.dat | jq .
```

También se puede usar como librería:

```rust
use mfconv::{decode, ebcdic};

assert_eq!(ebcdic::decode(&[0xC8, 0xD6, 0xD3, 0xC1]), "HOLA");
assert_eq!(decode::packed(&[0x01, 0x23, 0x45, 0x6D]), Ok(-123456));
```

## Estructura

```
src/ebcdic.rs   tabla CP037 y conversión EBCDIC <-> Unicode
src/decode.rs   COMP-3, zoned, binario y formateo decimal exacto
src/layout.rs   parseo y validación del layout, decodificación de registros
src/reader.rs   lectura de registros FB y VB (RDW)
src/output.rs   CSV (RFC 4180) y JSON Lines
src/main.rs     CLI
tests/cli.rs    tests de punta a punta sobre el binario
```

El CI corre `cargo fmt`, `clippy -D warnings` y los tests en Linux, Windows y macOS.

## Roadmap

- [ ] Otras code pages (1047, 284 para español, 500)
- [ ] Generar el layout directamente desde un copybook COBOL
- [ ] Soporte de `OCCURS` y `REDEFINES`
- [ ] Salida a Parquet

## Cómo levantarlo

Requisito: [Rust](https://rustup.rs) estable.

```bash
git clone https://github.com/facundogirardi/mfconv && cd mfconv
cargo build --release
cargo run --example gen_sample          # genera samples/cuentas.dat
cargo run --release -- --layout samples/cuentas.layout samples/cuentas.dat
```

## Flujo de trabajo con Git

- `main` es la rama estable: siempre compila y pasa los tests.
- Cada cambio se hace en una rama corta que sale de `main`, con un prefijo según el tipo: `feat/`, `fix/`, `docs/` o `chore/`.
- Los commits son chicos y describen qué cambia y por qué (por ejemplo, `fix: redondeo de importes negativos`).
- Se abre un Pull Request contra `main`. GitHub Actions corre `cargo fmt --check`, `clippy` sin warnings y `cargo test`. Se mergea solo con el CI en verde.

```bash
git switch main && git pull
git switch -c feat/mi-cambio
# cambios + tests; antes de subir, lo mismo que corre el CI:
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
git add -A && git commit -m "feat: descripción del cambio"
git push -u origin feat/mi-cambio
gh pr create --fill
```

## Licencia

MIT

<!-- portfolio:start -->
---

### Más proyectos

Este repo forma parte de mi portfolio de **Go, Cloud (GCP), Python e IA aplicada a la modernización mainframe**.

| Proyecto | Qué hace | Stack |
|---|---|---|
| [legacy2go-ai](https://github.com/facundogirardi/legacy2go-ai) | Traduce Natural, COBOL y JCL a Go idiomático usando Claude | Go · IA |
| [mainframe-mcp](https://github.com/facundogirardi/mainframe-mcp) | Servidor MCP para que agentes de IA analicen JCL de z/OS | Python · MCP |
| [recordlayout-web](https://github.com/facundogirardi/recordlayout-web) | Diseños de registro COBOL/Natural en la web ([demo](https://recordlayout-web-copognmqpa-uc.a.run.app/#ejemplo=MOVIM.cbl)) | Go · TypeScript · Cloud Run |
| [recordlayout](https://github.com/facundogirardi/recordlayout) | CLI de diseños de registro a JSON/CSV con totales | Go |
| [gcp-mainframe-ingest](https://github.com/facundogirardi/gcp-mainframe-ingest) | Pipeline serverless GCS → Eventarc → Cloud Run → BigQuery con Terraform | Go · GCP |
| [go-scraper](https://github.com/facundogirardi/go-scraper) | Crawler concurrente con CLI y versión web en tiempo real ([demo](https://go-scraper-web-copognmqpa-uc.a.run.app)) | Go · TypeScript · Cloud Run |
| [go-para-natural](https://github.com/facundogirardi/go-para-natural) | Curso de Go para programadores Natural/ADABAS | Go |

[Perfil de GitHub](https://github.com/facundogirardi) · [CV](https://storage.googleapis.com/cv-facundo-2026/CV-Facundo-Girardi.pdf) · [LinkedIn](https://www.linkedin.com/in/facundo-girardi/)
<!-- portfolio:end -->
