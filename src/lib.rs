//! `mfconv`: conversión de archivos binarios de mainframe a formatos abiertos.
//!
//! - [`ebcdic`]: texto EBCDIC (CP037) <-> Unicode
//! - [`decode`]: COMP-3, zoned decimal y binario
//! - [`layout`]: diseño de registro y decodificación de campos
//! - [`reader`]: registros de largo fijo (FB) o variable con RDW (VB)
//! - [`output`]: escritura en CSV o JSON Lines

pub mod decode;
pub mod ebcdic;
pub mod layout;
pub mod output;
pub mod reader;
