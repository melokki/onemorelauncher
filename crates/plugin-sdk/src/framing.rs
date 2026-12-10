//! Bounded newline-delimited JSON. stdout is reserved for protocol frames.
use serde::{Serialize, de::DeserializeOwned};
use std::io::{self, BufRead, Read, Write};

/// Maximum JSON payload size, excluding the terminating LF.
pub const MAX_FRAME_BYTES: usize = 256 * 1024;

/// Read exactly one frame. A clean EOF returns None; truncated frames fail.
/// After any framing error, the caller must close the connection.
pub fn read_frame<T: DeserializeOwned>(reader: &mut impl BufRead) -> io::Result<Option<T>> {
    let mut bytes = Vec::new();
    let n = reader.take((MAX_FRAME_BYTES + 1) as u64).read_until(b'\n', &mut bytes)?;
    if n == 0 { return Ok(None); }
    if bytes.last() != Some(&b'\n') {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "oversized or truncated protocol frame"));
    }
    bytes.pop();
    serde_json::from_slice(&bytes).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Serialize before writing, so oversized messages do not partially reach stdout.
pub fn write_frame<T: Serialize>(writer: &mut impl Write, value: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec(value).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "oversized protocol frame"));
    }
    writer.write_all(&bytes)?;
    writer.write_all(b"\n")?;
    writer.flush()
}
