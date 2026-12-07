//! Lectura de registros de largo fijo (RECFM=FB) o variable con RDW (RECFM=VB).

use std::io::{self, BufReader, ErrorKind, Read};

/// Cómo se delimitan los registros en el archivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Framing {
    /// Todos los registros miden lo mismo.
    Fixed(usize),
    /// Cada registro empieza con un RDW de 4 bytes: largo (2 bytes, incluye el RDW) + 2 bytes en cero.
    Rdw,
}

/// Iterador de registros.
pub struct Records<R: Read> {
    inner: BufReader<R>,
    framing: Framing,
}

impl<R: Read> Records<R> {
    pub fn new(reader: R, framing: Framing) -> Self {
        Records {
            inner: BufReader::with_capacity(256 * 1024, reader),
            framing,
        }
    }
}

/// Lee hasta llenar `buf` o llegar al fin; devuelve cuántos bytes leyó.
fn read_full(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

fn read_record(r: &mut impl Read, len: usize) -> Option<io::Result<Vec<u8>>> {
    let mut buf = vec![0u8; len];
    match read_full(r, &mut buf) {
        Ok(0) if len > 0 => None,
        Ok(k) if k == len => Some(Ok(buf)),
        Ok(k) => Some(Err(io::Error::new(
            ErrorKind::UnexpectedEof,
            format!("registro incompleto: {k} de {len} bytes"),
        ))),
        Err(e) => Some(Err(e)),
    }
}

impl<R: Read> Iterator for Records<R> {
    type Item = io::Result<Vec<u8>>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.framing {
            Framing::Fixed(len) => read_record(&mut self.inner, len),
            Framing::Rdw => {
                let mut rdw = [0u8; 4];
                match read_full(&mut self.inner, &mut rdw) {
                    Ok(0) => return None,
                    Ok(4) => {}
                    Ok(k) => {
                        let msg = format!("RDW incompleto: {k} de 4 bytes");
                        return Some(Err(io::Error::new(ErrorKind::UnexpectedEof, msg)));
                    }
                    Err(e) => return Some(Err(e)),
                }
                let len = usize::from(u16::from_be_bytes([rdw[0], rdw[1]]));
                if len < 4 || rdw[2] != 0 || rdw[3] != 0 {
                    let msg = format!("RDW inválido: {rdw:02X?}");
                    return Some(Err(io::Error::new(ErrorKind::InvalidData, msg)));
                }
                if len == 4 {
                    return Some(Ok(Vec::new()));
                }
                match read_record(&mut self.inner, len - 4) {
                    None => Some(Err(io::Error::new(
                        ErrorKind::UnexpectedEof,
                        "falta el cuerpo del registro",
                    ))),
                    other => other,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn largo_fijo() {
        let data: &[u8] = &[1, 2, 3, 4, 5, 6];
        let recs: Vec<_> = Records::new(data, Framing::Fixed(3))
            .collect::<io::Result<_>>()
            .unwrap();
        assert_eq!(recs, vec![vec![1, 2, 3], vec![4, 5, 6]]);
    }

    #[test]
    fn largo_fijo_incompleto() {
        let data: &[u8] = &[1, 2, 3, 4];
        let mut it = Records::new(data, Framing::Fixed(3));
        assert!(it.next().unwrap().is_ok());
        let e = it.next().unwrap().unwrap_err();
        assert_eq!(e.kind(), ErrorKind::UnexpectedEof);
        assert!(it.next().is_none());
    }

    #[test]
    fn variable_con_rdw() {
        let data: &[u8] = &[0, 6, 0, 0, 0xAA, 0xBB, 0, 5, 0, 0, 0xCC];
        let recs: Vec<_> = Records::new(data, Framing::Rdw)
            .collect::<io::Result<_>>()
            .unwrap();
        assert_eq!(recs, vec![vec![0xAA, 0xBB], vec![0xCC]]);
    }

    #[test]
    fn rdw_invalido() {
        let data: &[u8] = &[0, 2, 0, 0];
        let mut it = Records::new(data, Framing::Rdw);
        let e = it.next().unwrap().unwrap_err();
        assert_eq!(e.kind(), ErrorKind::InvalidData);
    }
}
