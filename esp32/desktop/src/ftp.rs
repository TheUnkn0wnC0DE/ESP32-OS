//! Password-protected FTP access to the SD card.
//! The FTP feature is opt-in and never exposes internal settings or applications.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

pub static ENABLED: AtomicBool = AtomicBool::new(false);
pub static STATUS: AtomicU8 = AtomicU8::new(OFF);

pub const OFF: u8 = 0;
pub const WAITING: u8 = 1;
pub const READY: u8 = 2;
pub const NO_STORAGE: u8 = 3;
pub const ERROR: u8 = 4;
pub const NO_PASSWORD: u8 = 5;

const TICK: Duration = Duration::from_millis(250);
const PASSWORD: Option<&str> = option_env!("ESP32OS_FTP_PASSWORD");

/// A compile-time password is deliberately not exposed through the FTP root.
pub fn password_valid(password: &str) -> bool {
    (8..=64).contains(&password.len()) && password.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// Constant-time password comparison for FTP authentication.
pub fn password_matches(expected: &str, supplied: &str) -> bool {
    if expected.len() != supplied.len() {
        return false;
    }
    expected.bytes().zip(supplied.bytes()).fold(0u8, |difference, (a, b)| difference | (a ^ b)) == 0
}

pub fn start(sd_root: &'static str, card_available: fn() -> bool) {
    if let Err(error) = std::thread::Builder::new().name("ftp".into()).stack_size(16 * 1024).spawn(move || {
        loop {
            if !ENABLED.load(Ordering::Acquire) {
                STATUS.store(OFF, Ordering::Release);
            } else if PASSWORD.is_none_or(|password| !password_valid(password)) {
                STATUS.store(NO_PASSWORD, Ordering::Release);
            } else if !card_available() || !Path::new(sd_root).is_dir() {
                STATUS.store(NO_STORAGE, Ordering::Release);
            } else if !kern::wlan::zustand().verbunden {
                STATUS.store(WAITING, Ordering::Release);
            } else {
                match TcpListener::bind((Ipv4Addr::UNSPECIFIED, 21)) {
                    Ok(listener) => {
                        STATUS.store(READY, Ordering::Release);
                        if let Err(error) = serve(&listener, Path::new(sd_root), &ENABLED, || {
                            kern::wlan::zustand().verbunden && card_available()
                        }) {
                            kern::sys::debug_text(&format!("FTP: {error}"));
                            STATUS.store(ERROR, Ordering::Release);
                        }
                    }
                    Err(error) => {
                        kern::sys::debug_text(&format!("FTP: bind: {error}"));
                        STATUS.store(ERROR, Ordering::Release);
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }) {
        kern::sys::debug_text(&format!("FTP: thread: {error}"));
        STATUS.store(ERROR, Ordering::Release);
    }
}

fn serve(listener: &TcpListener, root: &Path, enabled: &AtomicBool, available: impl Fn() -> bool) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    while enabled.load(Ordering::Acquire) && available() {
        match listener.accept() {
            Ok((stream, _)) => {
                if let Err(error) = session(stream, root, enabled) {
                    kern::sys::debug_text(&format!("FTP session: {error}"));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(TICK);
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn reply(stream: &mut TcpStream, text: &str) -> io::Result<()> {
    write!(stream, "{text}\r\n")
}

fn resolve(root: &Path, cwd: &str, input: &str) -> io::Result<(String, PathBuf)> {
    let mut parts = Vec::new();
    let combined = if input.starts_with('/') { input.to_string() } else { format!("{cwd}/{input}") };
    for part in combined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(io::Error::new(io::ErrorKind::PermissionDenied, "outside FTP root"));
                }
            }
            part if part.contains(['\\', ':', '\0', '\r', '\n']) => {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid path"));
            }
            part => parts.push(part),
        }
    }
    let mut path = root.to_path_buf();
    for part in parts {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "symlink"));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok((
        format!(
            "/{}",
            path.strip_prefix(root)
                .unwrap_or(root)
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
        ),
        path,
    ))
}

enum DataEndpoint {
    Passive(TcpListener),
    Active(SocketAddr),
}

fn data_connection(endpoint: Option<DataEndpoint>, peer: IpAddr, enabled: &AtomicBool) -> io::Result<TcpStream> {
    let endpoint = endpoint.ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "no data endpoint"))?;
    let listener = match endpoint {
        DataEndpoint::Active(address) => {
            let stream = TcpStream::connect_timeout(&address, Duration::from_secs(5))?;
            stream.set_read_timeout(Some(Duration::from_secs(2)))?;
            stream.set_write_timeout(Some(Duration::from_secs(2)))?;
            return Ok(stream);
        }
        DataEndpoint::Passive(listener) => listener,
    };
    listener.set_nonblocking(true)?;
    let start = Instant::now();
    while enabled.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(15) {
        match listener.accept() {
            Ok((stream, address)) if address.ip() == peer => {
                stream.set_read_timeout(Some(Duration::from_secs(2)))?;
                stream.set_write_timeout(Some(Duration::from_secs(2)))?;
                return Ok(stream);
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(TICK);
            }
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(io::ErrorKind::TimedOut, "data connection"))
}

fn transfer(mut source: impl Read, mut target: impl Write, enabled: &AtomicBool) -> io::Result<()> {
    let mut buffer = vec![0u8; 4096];
    let mut last = Instant::now();
    while enabled.load(Ordering::Acquire) {
        match source.read(&mut buffer) {
            Ok(0) => return target.flush(),
            Ok(count) => {
                target.write_all(&buffer[..count])?;
                last = Instant::now();
            }
            Err(error)
                if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)
                    && last.elapsed() < Duration::from_secs(30) =>
            {
                continue;
            }
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(io::ErrorKind::Interrupted, "server disabled"))
}

/// Write a new file beside the target and rename it only after the complete
/// transfer has finished. An interrupted upload leaves the old file intact.
pub fn store_atomic(target: &Path, source: &mut impl Read, enabled: &AtomicBool) -> io::Result<()> {
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid target name"))?;
    let temporary = target.with_file_name(format!("{file_name}.ftp.tmp"));
    let _ = fs::remove_file(&temporary);
    let mut file = File::create(&temporary)?;
    let result = transfer(source, &mut file, enabled).and_then(|_| file.sync_all());
    if result.is_ok() && enabled.load(Ordering::Acquire) {
        match fs::rename(&temporary, target) {
            Ok(_) => Ok(()),
            Err(error) => {
                let _ = fs::remove_file(&temporary);
                Err(error)
            }
        }
    } else {
        let _ = fs::remove_file(&temporary);
        result.and_then(|_| Err(io::Error::new(io::ErrorKind::Interrupted, "server disabled")))
    }
}

fn session(mut control: TcpStream, root: &Path, enabled: &AtomicBool) -> io::Result<()> {
    control.set_read_timeout(Some(Duration::from_secs(1)))?;
    control.set_write_timeout(Some(Duration::from_secs(2)))?;
    let peer = control.peer_addr()?.ip();
    let local = control.local_addr()?;
    let mut endpoint: Option<DataEndpoint> = None;
    let mut cwd = "/".to_string();
    let mut rename_from: Option<(String, PathBuf)> = None;
    let mut logged_in = false;
    let mut user_ok = false;
    let mut line = Vec::new();
    let mut last = Instant::now();
    reply(&mut control, "220 ESP32-OS FTP")?;

    while enabled.load(Ordering::Acquire) && last.elapsed() < Duration::from_secs(300) {
        let mut byte = [0u8; 1];
        match control.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                continue;
            }
            Err(error) => return Err(error),
        }
        last = Instant::now();
        if byte[0] != b'\n' {
            if line.len() >= 1024 {
                reply(&mut control, "500 Command too long")?;
                break;
            }
            line.push(byte[0]);
            continue;
        }
        let text = match std::str::from_utf8(&line) {
            Ok(text) => text.trim_end_matches('\r'),
            Err(_) => {
                reply(&mut control, "500 Invalid UTF-8")?;
                line.clear();
                continue;
            }
        };
        let (command, argument) = text.split_once(' ').unwrap_or((text, ""));
        let command = command.to_ascii_uppercase();
        let argument = argument.trim_start();

        match command.as_str() {
            "USER" => {
                logged_in = false;
                user_ok = argument.eq_ignore_ascii_case("ftp");
                reply(&mut control, if user_ok { "331 Password required" } else { "530 FTP login required" })?;
            }
            "PASS" if user_ok => {
                let authenticated =
                    PASSWORD.is_some_and(|password| password_valid(password) && password_matches(password, argument));
                logged_in = authenticated;
                reply(&mut control, if authenticated { "230 Logged in" } else { "530 Authentication failed" })?;
            }
            "QUIT" => {
                reply(&mut control, "221 Goodbye")?;
                break;
            }
            _ if !logged_in => reply(&mut control, "530 Please login")?,
            "SYST" => reply(&mut control, "215 UNIX Type: L8")?,
            "FEAT" => control.write_all(b"211-Features\r\n EPSV\r\n UTF8\r\n SIZE\r\n211 End\r\n")?,
            "OPTS" if argument.eq_ignore_ascii_case("UTF8 ON") => reply(&mut control, "200 UTF8 enabled")?,
            "TYPE" if matches!(argument, "I" | "A" | "L 8") => reply(&mut control, "200 Type set")?,
            "NOOP" => reply(&mut control, "200 OK")?,
            "PWD" | "XPWD" => reply(&mut control, &format!("257 \"{}\"", cwd.replace('"', "\"\"")))?,
            "CWD" | "CDUP" => {
                let path = if command == "CDUP" { ".." } else { argument };
                match resolve(root, &cwd, path) {
                    Ok((name, path)) if path.is_dir() => {
                        cwd = name;
                        reply(&mut control, "250 Directory changed")?;
                    }
                    _ => reply(&mut control, "550 Directory unavailable")?,
                }
            }
            "PASV" | "EPSV" => {
                endpoint = None;
                match (local, TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))) {
                    (SocketAddr::V4(address), Ok(listener)) => {
                        let port = listener.local_addr()?.port();
                        if command == "EPSV" {
                            reply(&mut control, &format!("229 Entering Extended Passive Mode (|||{port}|)"))?;
                        } else {
                            let [a, b, c, d] = address.ip().octets();
                            reply(
                                &mut control,
                                &format!("227 Entering Passive Mode ({a},{b},{c},{d},{},{})", port / 256, port % 256),
                            )?;
                        }
                        endpoint = Some(DataEndpoint::Passive(listener));
                    }
                    _ => reply(&mut control, "425 Cannot open passive socket")?,
                }
            }
            "PORT" => {
                endpoint = None;
                let values: Option<Vec<u8>> = argument.split(',').map(|part| part.parse::<u8>().ok()).collect();
                if let Some(values) = values.filter(|values| values.len() == 6) {
                    let ip = Ipv4Addr::new(values[0], values[1], values[2], values[3]);
                    let port = u16::from(values[4]) * 256 + u16::from(values[5]);
                    if IpAddr::V4(ip) == peer && port >= 1024 {
                        endpoint = Some(DataEndpoint::Active(SocketAddr::from((ip, port))));
                        reply(&mut control, "200 Active data connection set")?;
                    } else {
                        reply(&mut control, "501 Invalid data address")?;
                    }
                } else {
                    reply(&mut control, "501 Invalid data address")?;
                }
            }
            "SIZE" => match resolve(root, &cwd, argument).and_then(|(_, path)| fs::metadata(path)) {
                Ok(metadata) if metadata.is_file() => {
                    reply(&mut control, &format!("213 {}", metadata.len()))?;
                }
                _ => reply(&mut control, "550 File unavailable")?,
            },
            "RNFR" => match resolve(root, &cwd, argument) {
                Ok((name, path)) if name != "/" && path.exists() => {
                    rename_from = Some((name, path));
                    reply(&mut control, "350 Send RNTO")?;
                }
                _ => {
                    rename_from = None;
                    reply(&mut control, "550 File unavailable")?;
                }
            },
            "RNTO" => {
                let result = rename_from
                    .take()
                    .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing RNFR"))
                    .and_then(|(_, source)| {
                        let (name, target) = resolve(root, &cwd, argument)?;
                        if name == "/" {
                            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "storage root"));
                        }
                        fs::rename(source, target)
                    });
                reply(&mut control, if result.is_ok() { "250 Renamed" } else { "550 Rename failed" })?;
            }
            "LIST" | "NLST" | "RETR" | "STOR" => {
                let name = if matches!(command.as_str(), "LIST" | "NLST")
                    && (argument.is_empty() || argument.starts_with('-'))
                {
                    "."
                } else {
                    argument
                };
                match resolve(root, &cwd, name) {
                    Ok((_, path)) => {
                        if endpoint.is_none() {
                            reply(&mut control, "425 Set a data connection")?;
                        } else {
                            reply(&mut control, "150 Opening data connection")?;
                            let result = data_connection(endpoint.take(), peer, enabled).and_then(|mut data| {
                                match command.as_str() {
                                    "RETR" => {
                                        let mut file = File::open(path)?;
                                        transfer(&mut file, &mut data, enabled)
                                    }
                                    "STOR" => store_atomic(&path, &mut data, enabled),
                                    _ => {
                                        if path.is_dir() {
                                            for entry in fs::read_dir(path)? {
                                                let entry = entry?;
                                                let name = entry.file_name().to_string_lossy().into_owned();
                                                if name.contains(['\r', '\n']) {
                                                    continue;
                                                }
                                                if entry.file_type()?.is_symlink() {
                                                    continue;
                                                }
                                                let metadata = entry.metadata()?;
                                                if command == "NLST" {
                                                    write!(data, "{name}\r\n")?;
                                                } else {
                                                    write!(
                                                        data,
                                                        "{}rw-rw-rw- 1 ftp ftp {} Jan 01 00:00 {name}\r\n",
                                                        if metadata.is_dir() { 'd' } else { '-' },
                                                        metadata.len()
                                                    )?;
                                                }
                                            }
                                            data.flush()
                                        } else {
                                            Err(io::Error::new(io::ErrorKind::NotFound, "directory unavailable"))
                                        }
                                    }
                                }
                            });
                            reply(
                                &mut control,
                                if result.is_ok() { "226 Transfer complete" } else { "451 Transfer failed" },
                            )?;
                        }
                    }
                    Err(_) => reply(&mut control, "550 Invalid path")?,
                }
            }
            "DELE" | "MKD" | "RMD" => {
                let result = resolve(root, &cwd, argument).and_then(|(name, path)| {
                    if name == "/" {
                        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "storage root"));
                    }
                    match command.as_str() {
                        "DELE" => fs::remove_file(path),
                        "MKD" => fs::create_dir(path),
                        _ => fs::remove_dir(path),
                    }?;
                    Ok(name)
                });
                match result {
                    Ok(name) if command == "MKD" => {
                        reply(&mut control, &format!("257 \"{}\" created", name.replace('"', "\"\"")))?;
                    }
                    Ok(_) => reply(&mut control, "250 Done")?,
                    Err(_) => reply(&mut control, "550 Operation failed")?,
                }
            }
            _ => reply(&mut control, "502 Command not supported")?,
        }
        line.clear();
    }
    Ok(())
}
