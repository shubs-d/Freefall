//! Per-task Hyprland subscriptions. Events only wake a fresh state check.
//! Never log, persist or pass compositor event payloads to the provider.
use std::{
    io::{BufRead, BufReader, Read},
    os::unix::net::UnixStream,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Debug)]
pub struct WindowEvents(BufReader<UnixStream>);

impl WindowEvents {
    pub fn subscribe() -> Option<Self> {
        let id = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
        if id.is_empty() || id.contains('/') || id.starts_with('.') {
            return None;
        }
        let root = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
        let socket = UnixStream::connect(root.join("hypr").join(id).join(".socket2.sock")).ok()?;
        Some(Self(BufReader::new(socket)))
    }
    fn changed(&mut self, timeout: Duration) -> std::io::Result<bool> {
        let deadline = Instant::now() + timeout;
        let mut line = Vec::new();
        while Instant::now() < deadline {
            self.0.get_ref().set_read_timeout(Some(
                deadline
                    .saturating_duration_since(Instant::now())
                    .max(Duration::from_millis(1)),
            ))?;
            line.clear();
            if (&mut self.0).take(8192).read_until(b'\n', &mut line)? == 0 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            if matches!(
                line.split(|b| *b == b'>').next(),
                Some(
                    b"activewindow"
                        | b"activewindowv2"
                        | b"openwindow"
                        | b"closewindow"
                        | b"windowtitle"
                        | b"windowtitlev2"
                        | b"workspace"
                        | b"workspacev2"
                        | b"movewindow"
                        | b"focusedmon"
                )
            ) {
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub fn wait(subscription: &mut Option<Self>, timeout: Duration) {
        if let Some(events) = subscription {
            match events.changed(timeout) {
                Ok(_) => return,
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    return;
                }
                Err(_) => *subscription = None,
            }
        }
        std::thread::sleep(timeout);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn filters_noise() -> std::io::Result<()> {
        let (read, mut write) = UnixStream::pair()?;
        write.write_all(b"mouse>>noise\nactivewindowv2>>123\n")?;
        assert!(WindowEvents(BufReader::new(read)).changed(Duration::from_millis(100))?);
        Ok(())
    }
}
