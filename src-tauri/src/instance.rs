use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

/// Attempts to wake an existing Detector instance via its localhost TCP port stored in lock_path.
/// Returns `true` if an existing instance responded `"OK"` (meaning this process should exit).
pub fn try_wake_existing_instance(lock_path: &Path) -> bool {
    let Ok(raw) = std::fs::read_to_string(lock_path) else {
        return false;
    };
    let Ok(port) = raw.trim().parse::<u16>() else {
        return false;
    };
    if port == 0 {
        return false;
    }
    let addr = format!("127.0.0.1:{port}").parse().ok();
    let Some(sock_addr) = addr else {
        return false;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&sock_addr, Duration::from_millis(250)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
    if stream.write_all(b"WAKE\n").is_err() {
        return false;
    }
    let mut buf = [0u8; 16];
    match stream.read(&mut buf) {
        Ok(n) if n > 0 && std::str::from_utf8(&buf[..n]).unwrap_or("").contains("OK") => true,
        _ => false,
    }
}

/// Binds an ephemeral localhost TCP listener for future instance wakeups and writes its port to lock_path.
pub fn bind_instance_listener(lock_path: &Path) -> Option<TcpListener> {
    if let Some(parent) = lock_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    let _ = std::fs::write(lock_path, port.to_string());
    Some(listener)
}
