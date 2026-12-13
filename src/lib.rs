//! `mfconv`: conversión de archivos binarios de mainframe a formatos abiertos.
//!
//! - [`ebcdic`]: texto EBCDIC (CP037) <-> Unicode
//! - [`decode`]: COMP-3, zoned decimal y binario
//! - [`layout`]: diseño de registro y decodificación de campos
//! - [`natural`]: diseño de registro a partir de un `DEFINE DATA` de Natural
//! - [`reader`]: registros de largo fijo (FB) o variable con RDW (VB)
//! - [`output`]: escritura en CSV, JSON o JSON Lines

pub mod decode;
pub mod ebcdic;
pub mod layout;
pub mod natural;
pub mod output;
pub mod reader;
