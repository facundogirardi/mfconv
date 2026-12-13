# mfconv

[![CI](https://github.com/facundogirardi/mfconv/actions/workflows/ci.yml/badge.svg)](https://github.com/facundogirardi/mfconv/actions/workflows/ci.yml)
![Rust](https://img.shields.io/badge/Rust-stable-000000?logo=rust)
![Dependencias](https://img.shields.io/badge/dependencias-0-brightgreen)

CLI en **Rust** que convierte archivos **binarios de mainframe** a **CSV**, **JSON** o **JSON Lines**, a partir del diseño de registro. El diseño se toma de:

- un **copybook COBOL**, pasado a un archivo de layout simple, o
- directamente de un **programa o data area Natural** (`DEFINE DATA`), sin pasarlo a mano.

Además, el diseño mismo (de COBOL o de Natural) se puede **exportar a CSV o JSON** para documentarlo.

Cuando un archivo baja del mainframe en modo binario, no se puede abrir con nada: el texto está en **EBCDIC**, los importes en **COMP-3** / **P** (decimal empaquetado) y los contadores en binario big-endian. `mfconv` lo decodifica campo por campo con precisión exacta y sin dependencias externas.

```
# con el diseño de un copybook COBOL
$ mfconv --layout samples/cuentas.layout samples/cuentas.dat
cuenta,titular,saldo,fecha_alta,sucursal
0000012345,"Núñez, Ana",1234567.89,20190315,101
0000067890,"O'Brien ""Tito""",-42.50,20250101,7
0000099999,Pérez Juan,,0,-1
3 registros convertidos, 0 con errores

# con el diseño de un programa Natural, a JSON
$ mfconv --layout samples/CUENTAS.NSP --record CUENTA -f json samples/cuentas.dat
[
{"#NUMERO":"0000012345","#TITULAR":"Núñez, Ana","#SALDO":1234567.89,"#FECHA-ALTA":20190315,"#SUCURSAL":101},
...
]
```

## Objetivo

- Poder **leer archivos binarios de mainframe** (EBCDIC, COMP-3, binarios big-endian) y llevarlos a CSV, JSON o JSON Lines con precisión exacta.
- Usar el diseño de registro que ya existe, sea de un **copybook COBOL** o de un **programa Natural**, y poder exportarlo a CSV o JSON.
- Hacerlo con un binario chico, rápido y sin dependencias, escrito en Rust.

## Qué soporta

| Tipo | COBOL | Natural | Ejemplo en bytes | Resultado |
|---|---|---|---|---|
| `char` | `PIC X(n)` | `(An)` | `C8 D6 D3 C1` (EBCDIC CP037) | `HOLA` |
| `packed` | `PIC S9(n)V99 COMP-3` | `(Pn.2)`, `(D)`, `(T)` | `01 23 45 6D` | `-1234.56` |
| `zoned` | `PIC S9(n)` DISPLAY | `(Nn)` | `F1 F2 D3` | `-123` |
| `binary` | `PIC S9(4) COMP` (2, 4 u 8 bytes) | `(I1)`, `(I2)`, `(I4)` | `FF FE` | `-2` |
| `hex` | cualquier cosa | `(Bn)`, `(L)`, `(C)`, `(Un)`, `(F4)`, `(F8)` | `00 AB` | `00AB` |

- Registros de **largo fijo** (RECFM=FB) o **variable con RDW** (RECFM=VB, `--rdw`)
- **Precisión exacta**: los importes se manejan como enteros de 128 bits con escala, nunca como `float`
- Campos numéricos en blanco (`0x40`) → `null`
- Errores con el número de registro y el campo; `--skip-errors` para informar y seguir
- Lectura y escritura en *streaming*: procesa archivos de varios GB con memoria constante

## Diseño de registro

`--layout` recibe el diseño de una de estas dos formas.

### Desde COBOL: archivo de layout

Un archivo de texto con un campo por línea, armado a partir del copybook. Las posiciones son 1-based, igual que en el diseño de registro:

```text
# Maestro de cuentas (RECFM=FB, LRECL=52)
#
#   01 REG-CUENTA.
#      05 CTA-NUMERO     PIC X(10).
#      05 CTA-TITULAR    PIC X(25).
#      05 CTA-SALDO      PIC S9(11)V99 COMP-3.
#      05 CTA-FECHA-ALTA PIC 9(8).
#      05 CTA-SUCURSAL   PIC S9(4) COMP.
record_length 52

# nombre      inicio  largo  tipo    decimales
cuenta        1       10     char
titular       11      25     char
saldo         36      7      packed  2
fecha_alta    43      8      zoned
sucursal      51      2      binary
```

Al cargarlo se valida que los campos no se superpongan, que entren en el registro y que el largo sea válido para el tipo (COMP-3 hasta 16 bytes, binario de 1, 2, 4 u 8).

### Desde Natural: el programa o la data area

`--layout` acepta directamente un programa, subprograma o data area **Natural** (Software AG). Se detecta por la extensión (`.NSP`, `.NSN`, `.NSL`, `.NSA`, `.NSG`...) o porque el texto tiene `DEFINE DATA`; `--natural` lo fuerza. Las posiciones y largos se calculan solos.

```text
DEFINE DATA
LOCAL USING CUENTAL
LOCAL
1 #CUENTA
  2 #NUMERO       (A10)
  2 #TITULAR      (A25)
  2 #SALDO        (P11.2)
  2 #FECHA-ALTA   (N8)
  2 #SUCURSAL     (I2)
1 #TOTAL          (P15.2) INIT <0>
END-DEFINE
```

`--record` elige la estructura de nivel 1 que describe el registro del archivo (con o sin `#`). Sin `--record` se toman todas las de nivel 1, en orden, salvo las vistas.

| Natural | Bytes | Se decodifica como |
|---|---|---|
| `An` | n | `char` |
| `Nn.m` | n+m | `zoned` con m decimales |
| `Pn.m` | (n+m)/2+1 | `packed` con m decimales |
| `I1` / `I2` / `I4` | 1 / 2 / 4 | `binary` |
| `D` / `T` | 4 / 7 | `packed` (P6 en días, P12 en décimas de segundo) |
| `Bn`, `Un`, `F4`/`F8`, `L`, `C` | n, 2n, 4/8, 1, 2 | `hex` |

- Arrays (`(A5/1:10)`, `(N3/1:5,1:2)`) y grupos con dimensión (`1 #TABLA (1:10)`): cada ocurrencia es una columna (`#NOMBRE(1)`, `#NOMBRE(1,2)`). Como en Natural, cada campo de un grupo con dimensión ocupa un bloque contiguo con todas sus ocurrencias.
- `LOCAL/PARAMETER/GLOBAL USING`: la data area se busca en la carpeta del fuente (`CUENTAL.NSL`, sin distinguir mayúsculas). Si no está, se avisa y se sigue.
- `REDEFINE` no agrega columnas: vale la definición original.
- Comentarios (`*`, `**`, `/*`) e `INIT`/`CONST <...>` de varias líneas se ignoran. También entiende el listado del editor de data areas (`2 #NUMERO  N 10`).
- Campos `DYNAMIC`, dimensiones variables (`1:#N`) y campos de vistas sin formato (el formato está en el DDM) no tienen posición fija: si quedan dentro del registro elegido, `mfconv` lo informa con la línea.

## Ejemplo completo: entrada y salida

### Entrada

**El archivo binario** `samples/cuentas.dat` (lo genera `cargo run --example gen_sample`): 3 registros de 52 bytes en EBCDIC. El primero, byte por byte:

```text
posición  bytes (hex)                                        campo         valor
1-10      F0 F0 F0 F0 F0 F1 F2 F3 F4 F5                      #NUMERO       "0000012345"   EBCDIC
11-35     D5 DE 49 85 A9 6B 40 C1 95 81 40 40 ... 40         #TITULAR      "Núñez, Ana"   EBCDIC + blancos
36-42     00 00 12 34 56 78 9C                               #SALDO        +123456789 → 1234567.89  (P11.2)
43-50     F2 F0 F1 F9 F0 F3 F1 F5                            #FECHA-ALTA   20190315       zoned (N8)
51-52     00 65                                              #SUCURSAL     101            binario (I2)
```

**El diseño**: el programa Natural `samples/CUENTAS.NSP` de arriba, o el layout COBOL `samples/cuentas.layout`. Los dos describen el mismo registro y dan los mismos valores; sólo cambian los nombres de las columnas.

### Salida de los datos

```
$ mfconv -l samples/CUENTAS.NSP -r CUENTA samples/cuentas.dat
```

CSV (`-f csv`, por defecto):

```csv
#NUMERO,#TITULAR,#SALDO,#FECHA-ALTA,#SUCURSAL
0000012345,"Núñez, Ana",1234567.89,20190315,101
0000067890,"O'Brien ""Tito""",-42.50,20250101,7
0000099999,Pérez Juan,,0,-1
```

JSON (`-f json`):

```json
[
{"#NUMERO":"0000012345","#TITULAR":"Núñez, Ana","#SALDO":1234567.89,"#FECHA-ALTA":20190315,"#SUCURSAL":101},
{"#NUMERO":"0000067890","#TITULAR":"O'Brien \"Tito\"","#SALDO":-42.50,"#FECHA-ALTA":20250101,"#SUCURSAL":7},
{"#NUMERO":"0000099999","#TITULAR":"Pérez Juan","#SALDO":null,"#FECHA-ALTA":0,"#SUCURSAL":-1}
]
```

JSON Lines (`-f jsonl`): lo mismo, un objeto por línea y sin los corchetes.

En el tercer registro el saldo viene en blancos (`40 40 ...`), por eso sale vacío en CSV y `null` en JSON. Los mensajes (`3 registros convertidos, 0 con errores`) van a stderr, así que no ensucian la salida.

### Salida del diseño (`--describe`)

`--describe` no lee datos: exporta el diseño de registro, un renglón por campo. Sirve para documentar un programa Natural o un copybook.

```
$ mfconv -l samples/CUENTAS.NSP -r CUENTA --describe
```

```csv
campo,inicio,fin,largo,tipo,decimales,formato
#NUMERO,1,10,10,char,0,A10
#TITULAR,11,35,25,char,0,A25
#SALDO,36,42,7,packed,2,P11.2
#FECHA-ALTA,43,50,8,zoned,0,N8
#SUCURSAL,51,52,2,binary,0,I2
```

```
$ mfconv -l samples/CUENTAS.NSP -r CUENTA --describe -f json
```

```json
[
{"campo":"#NUMERO","inicio":1,"fin":10,"largo":10,"tipo":"char","decimales":0,"formato":"A10"},
{"campo":"#TITULAR","inicio":11,"fin":35,"largo":25,"tipo":"char","decimales":0,"formato":"A25"},
{"campo":"#SALDO","inicio":36,"fin":42,"largo":7,"tipo":"packed","decimales":2,"formato":"P11.2"},
{"campo":"#FECHA-ALTA","inicio":43,"fin":50,"largo":8,"tipo":"zoned","decimales":0,"formato":"N8"},
{"campo":"#SUCURSAL","inicio":51,"fin":52,"largo":2,"tipo":"binary","decimales":0,"formato":"I2"}
]
```

Con el layout COBOL (`-l samples/cuentas.layout --describe`) sale igual, con los nombres del layout y la columna `formato` vacía.

## Uso

```
mfconv --layout <archivo> [opciones] <entrada | ->
mfconv --layout <archivo> --describe [opciones]

  -l, --layout <archivo>        diseño de registro o fuente Natural (obligatorio)
  -f, --format <csv|json|jsonl> formato de salida (por defecto: csv)
  -o, --output <archivo>        archivo de salida (por defecto: stdout)
      --natural                 interpreta el layout como fuente Natural
  -r, --record <nombre>         Natural: estructura de nivel 1 del registro
  -d, --describe                exporta el diseño en lugar de convertir datos
      --rdw                     registros de largo variable con RDW (RECFM=VB)
      --skip-errors             informa y saltea registros inválidos
```

Formatos de salida: `csv` (RFC 4180, con encabezado), `json` (un array con un objeto por registro) y `jsonl` (un objeto por línea, ideal para archivos grandes o `jq`).

> Desde la versión con soporte Natural, `-f json` escribe un array JSON. Para la salida anterior, un objeto por línea, usar `-f jsonl`.

```bash
cargo install --git https://github.com/facundogirardi/mfconv

# generar el archivo de ejemplo y convertirlo
cargo run --example gen_sample
mfconv -l samples/cuentas.layout -f jsonl samples/cuentas.dat | jq .

# el mismo archivo, con el diseño tomado del programa Natural
mfconv -l samples/CUENTAS.NSP -r CUENTA -f json samples/cuentas.dat

# documentar el diseño de un programa Natural
mfconv -l samples/CUENTAS.NSP -r CUENTA --describe -o cuenta.csv
```

También se puede usar como librería:

```rust
use mfconv::{decode, ebcdic};

assert_eq!(ebcdic::decode(&[0xC8, 0xD6, 0xD3, 0xC1]), "HOLA");
assert_eq!(decode::packed(&[0x01, 0x23, 0x45, 0x6D]), Ok(-123456));
```

Y el diseño de un fuente Natural:

```rust
use mfconv::natural;

let fuente = "DEFINE DATA LOCAL\n1 #REG\n  2 #NUMERO (A10)\n  2 #SALDO (P11.2)\nEND-DEFINE";
let diseño = natural::parse(fuente, Some("REG"), &|_| None).unwrap();
assert_eq!(diseño.layout.record_length, 17);
assert_eq!(diseño.layout.names(), vec!["#NUMERO", "#SALDO"]);
```

## Estructura

```
src/ebcdic.rs   tabla CP037 y conversión EBCDIC <-> Unicode
src/decode.rs   COMP-3, zoned, binario y formateo decimal exacto
src/layout.rs   parseo y validación del layout, decodificación de registros
src/natural.rs  diseño de registro desde un DEFINE DATA de Natural
src/reader.rs   lectura de registros FB y VB (RDW)
src/output.rs   CSV (RFC 4180), JSON y JSON Lines
src/main.rs     CLI
tests/cli.rs    tests de punta a punta sobre el binario
examples/       gen_sample: genera samples/cuentas.dat en EBCDIC
samples/        cuentas.layout, y el mismo diseño en Natural (CUENTAS.NSP + LDA CUENTAL.NSL)
```

El CI corre `cargo fmt`, `clippy -D warnings` y los tests en Linux, Windows y macOS.

## Roadmap

- [ ] Otras code pages (1047, 284 para español, 500)
- [x] Tomar el diseño de un programa o data area Natural
- [x] Exportar el diseño de registro a CSV o JSON
- [ ] Generar el layout directamente desde un copybook COBOL
- [ ] Fechas Natural (`D`/`T`) como fecha legible
- [ ] Soporte de `OCCURS` y `REDEFINES`
- [ ] Salida a Parquet

## Cómo levantarlo

Requisito: [Rust](https://rustup.rs) estable.

```bash
git clone https://github.com/facundogirardi/mfconv && cd mfconv
cargo build --release
cargo run --example gen_sample          # genera samples/cuentas.dat
cargo run --release -- --layout samples/cuentas.layout samples/cuentas.dat
cargo run --release -- --layout samples/CUENTAS.NSP --record CUENTA samples/cuentas.dat
cargo run --release -- --layout samples/CUENTAS.NSP --record CUENTA --describe -f json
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
