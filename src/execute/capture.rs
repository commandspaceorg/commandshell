//! TEE-ing piped child streams back to the terminal while recording whether
//! they produced output, for [`auto_keepalive`](super::keepalive).

use std::{
    io::{Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// A tee reader for one child stream.
pub(super) struct Capture {
    nonempty: Arc<AtomicBool>,
    done: mpsc::Receiver<()>,
}

pub(super) fn spawn_tee<R: Read + Send + 'static>(mut reader: R, is_stderr: bool) -> Capture {
    let nonempty = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&nonempty);
    let (done_tx, done) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    flag.store(true, Ordering::Relaxed);
                    if is_stderr {
                        let mut out = std::io::stderr().lock();
                        let _ = out.write_all(&buf[..n]);
                        let _ = out.flush();
                    } else {
                        let mut out = std::io::stdout().lock();
                        let _ = out.write_all(&buf[..n]);
                        let _ = out.flush();
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        let _ = done_tx.send(());
    });
    Capture { nonempty, done }
}

/// Wait briefly for captured pipes to drain after the child exits. A detached
/// grandchild may keep a pipe open, so never block indefinitely.
pub(super) fn drain(stdout: Option<Capture>, stderr: Option<Capture>) -> (bool, bool) {
    let deadline = Instant::now() + Duration::from_millis(100);
    let drain_one = |capture: Option<Capture>| -> bool {
        let Some(capture) = capture else {
            return false;
        };
        let remaining = deadline.saturating_duration_since(Instant::now());
        let _ = capture.done.recv_timeout(remaining);
        capture.nonempty.load(Ordering::Relaxed)
    };
    (drain_one(stdout), drain_one(stderr))
}
