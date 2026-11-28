//! SP-3 shared code: framing between broker and worker, and the Windows sandbox launcher.

pub mod frame {
    use std::io::{self, Read, Write};

    /// Max frame size. Files above 50 MB are excluded before parsing (config/exclusions.yaml).
    pub const MAX_FRAME: usize = 64 << 20;

    pub fn write(w: &mut impl Write, data: &[u8]) -> io::Result<()> {
        let len = u32::try_from(data.len()).map_err(|_| io::Error::other("frame too large"))?;
        w.write_all(&len.to_le_bytes())?;
        w.write_all(data)?;
        w.flush()
    }

    pub fn read(r: &mut impl Read) -> io::Result<Vec<u8>> {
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
}

pub const KIND_PDF: u8 = 1;
pub const KIND_DOCX: u8 = 2;
/// Test-only kinds (files named *.crash / *.hang) to exercise broker recovery.
pub const KIND_TEST_CRASH: u8 = 0xFE;
pub const KIND_TEST_HANG: u8 = 0xFD;

#[cfg(windows)]
pub mod sandbox;
