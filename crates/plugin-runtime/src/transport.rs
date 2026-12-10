use crate::Cancellation;
use std::{io::{self, Read, Write}, net::Shutdown, os::unix::net::UnixStream, time::{Duration, Instant}};

/// Recompute the absolute deadline for every read/write. A peer cannot extend
/// its budget by trickling bytes. Cancellation is checked between I/O slices.
pub(crate) struct DeadlineIo {
    stream: UnixStream,
    deadline: Instant,
    cancel: Cancellation,
}
impl DeadlineIo {
    pub fn new(stream: UnixStream) -> Self {
        Self { stream, deadline: Instant::now(), cancel: Cancellation::default() }
    }
    pub fn begin(&mut self, deadline: Instant, cancel: Cancellation) {
        self.deadline = deadline;
        self.cancel = cancel;
    }
    pub fn remaining(&self) -> io::Result<Duration> {
        if self.cancel.is_cancelled() { return Err(io::Error::other("plugin request cancelled")); }
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() { return Err(io::Error::new(io::ErrorKind::TimedOut, "plugin deadline exceeded")); }
        Ok(remaining.min(Duration::from_millis(25)))
    }
    pub fn close(&self) { let _ = self.stream.shutdown(Shutdown::Both); }
}
fn retry(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted)
}
impl Read for DeadlineIo {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            self.stream.set_read_timeout(Some(self.remaining()?))?;
            match self.stream.read(buffer) { Err(e) if retry(&e) => continue, result => return result }
        }
    }
}
impl Write for DeadlineIo {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        loop {
            self.stream.set_write_timeout(Some(self.remaining()?))?;
            match self.stream.write(buffer) { Err(e) if retry(&e) => continue, result => return result }
        }
    }
    fn flush(&mut self) -> io::Result<()> { self.stream.flush() }
}
