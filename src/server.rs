//! sd-server: the stable-diffusion.cpp engine, kept loaded between skins.

use serde_json::Value;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Idle seconds before the graphics memory is given back.
pub const IDLE_SECONDS: u64 = 120;

pub struct Server {
    child: Child,
    pub address: Address,
}

#[derive(Clone)]
pub struct Address {
    port: u16,
    key: String,
}

impl Server {
    pub fn spawn(root: &Path, exe: &str) -> Result<Self, String> {
        let port = TcpListener::bind(("127.0.0.1", 0)).and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();
        // Random key: only this app can drive the engine.
        let key = random_key()?;
        let child = Command::new(root.join(exe))
            .current_dir(root)
            .args(["--listen-ip", "127.0.0.1", "--listen-port", &port.to_string(), "--api-key", &key])
            .args(["--model-dir", "models", "--weight-residency-ttl", &IDLE_SECONDS.to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("The engine does not start: {e}"))?;
        let mut server = Self { child, address: Address { port, key } };
        die_with_app(&server.child)?;
        let start = Instant::now();
        while server.address.call("GET", "/sdcpp/v1/dgl/scripts", None).is_err() {
            if !server.alive() || start.elapsed() > Duration::from_secs(30) {
                return Err("The engine does not start".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(server)
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 256 bits from the random generator of Windows, in hexadecimal.
fn random_key() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    let ok = unsafe { windows_sys::Win32::Security::Cryptography::ProcessPrng(bytes.as_mut_ptr(), bytes.len()) };
    if ok == 0 {
        return Err("Windows gave no random key".into());
    }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Windows stops the engine with the app, even if the app crashes.
fn die_with_app(child: &Child) -> Result<(), String> {
    use std::sync::OnceLock;
    use windows_sys::Win32::System::JobObjects::*;
    static GROUP: OnceLock<usize> = OnceLock::new();
    // The job object stays open as long as the app runs; closing it kills the engine.
    let group = *GROUP.get_or_init(|| unsafe {
        let group = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = std::mem::size_of_val(&info) as u32;
        SetInformationJobObject(group, JobObjectExtendedLimitInformation, (&raw const info).cast(), size);
        group as usize
    });
    let ok = unsafe { AssignProcessToJobObject(group as _, child.as_raw_handle() as _) };
    if ok == 0 { Err(format!("The engine does not start: {}", std::io::Error::last_os_error())) } else { Ok(()) }
}

impl Address {
    pub fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let lost = |e: std::io::Error| format!("The engine stopped answering: {e}");
        let body = body.map(Value::to_string).unwrap_or_default();
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).map_err(lost)?;
        stream.set_read_timeout(Some(Duration::from_secs(20))).map_err(lost)?;
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Api-Key: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            self.port, self.key, body.len()
        );
        stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(body.as_bytes())).map_err(lost)?;
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).map_err(lost)?;
        parse(&answer)
    }
}

fn parse(answer: &[u8]) -> Result<Value, String> {
    let split = answer.windows(4).position(|w| w == b"\r\n\r\n").ok_or("incomplete answer from the engine")?;
    let head = String::from_utf8_lossy(&answer[..split]);
    let status = head.split(' ').nth(1).unwrap_or("");
    let body = &answer[split + 4..];
    if !status.starts_with('2') {
        return Err(format!("The engine refused the request ({status}): {}", String::from_utf8_lossy(body)));
    }
    serde_json::from_slice(body).map_err(|e| format!("unreadable answer from the engine: {e}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn keys() {
        let (a, b) = (super::random_key().unwrap(), super::random_key().unwrap());
        assert!(a.len() == 64 && a.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn answers() {
        assert_eq!(super::parse(b"HTTP/1.1 200 OK\r\nA: b\r\n\r\n{\"a\":1}").unwrap()["a"], 1);
        assert!(super::parse(b"HTTP/1.1 401 Unauthorized\r\n\r\n{}").unwrap_err().contains("401"));
        assert!(super::parse(b"HTTP/1.1 200").is_err());
    }
}
