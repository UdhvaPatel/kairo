//! Broker ⇄ worker framing: u32 little-endian length + payload.
//! Request payload: [kind tag u8][file bytes]. Response payload: JSON [`Reply`].

use crate::ParsedDoc;
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};

/// Files above 50 MB are excluded before parsing (config/exclusions.yaml); frames allow some slack.
pub const MAX_FRAME: usize = 64 << 20;

#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    Ok(ParsedDoc),
    Rejected(String),
}

pub fn write_frame(w: &mut impl Write, data: &[u8]) -> io::Result<()> {
    let len = u32::try_from(data.len()).map_err(|_| io::Error::other("frame too large"))?;
    if data.len() > MAX_FRAME {
        return Err(io::Error::other("frame too large"));
    }
    w.write_all(&len.to_le_bytes())?;
    w.write_all(data)?;
    w.flush()
}

pub fn read_frame(r: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let n = u32::from_le_bytes(len) as usize;
    if n > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_limits() {
        let mut buf = Vec::new();
        write_frame(&mut buf, b"hello").unwrap();
        assert_eq!(read_frame(&mut buf.as_slice()).unwrap(), b"hello");
        let huge = (u32::MAX).to_le_bytes();
        assert!(
            read_frame(&mut huge.as_slice()).is_err(),
            "oversized frame header rejected without allocating"
        );
    }
}
