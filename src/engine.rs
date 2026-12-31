//! Sends photos to the engine, follows progress and collects the skin.

use crate::server::{Address, Server, IDLE_SECONDS};
use crate::skin;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Three steps are enough: more steps change the skin less than a new seed does.
pub const STEPS: u32 = 3;
const SCRIPT: &str = include_str!("../scripts/skin.dgl");

const REQUIRED: [&str; 5] = [
    "engine/sd-server.exe",
    "models/flux-2-klein-base-4b-Q4_K_M.gguf",
    "models/sking_v73.safetensors",
    "models/flux2-vae.safetensors",
    "models/empty-prompt.npy",
];

#[derive(Default)]
pub struct Job {
    pub running: bool,
    pub cancelled: bool,
    pub step: u32,
    pub steps: u32,
    pub error: Option<String>,
    pub skin: Option<Vec<u8>>,
}

#[derive(Clone)]
pub struct Engine {
    root: PathBuf,
    pub job: Arc<Mutex<Job>>,
    server: Arc<Mutex<Option<Server>>>,
    /// Last time the model was known to be loaded.
    warm: Arc<Mutex<Option<Instant>>>,
}

enum Failure {
    Memory,
    Other(String),
}

impl From<String> for Failure {
    fn from(e: String) -> Self {
        Failure::Other(e)
    }
}

impl Engine {
    /// Finds the app folder.
    pub fn locate() -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let root = app_folder(&exe).ok_or("app folder not found")?;
        Ok(Self { root: root.to_path_buf(), job: Arc::default(), server: Arc::default(), warm: Arc::default() })
    }

    /// An engine with no files: requests can be tested, no skin can be made.
    #[cfg(test)]
    pub fn empty() -> Self {
        Self { root: "no-such-folder".into(), job: Arc::default(), server: Arc::default(), warm: Arc::default() }
    }

    pub fn missing(&self) -> Vec<&'static str> {
        REQUIRED.into_iter().filter(|f| !self.root.join(f).is_file()).collect()
    }

    /// Loads the model early, while the user is still picking a photo.
    pub fn warm_up(&self) {
        {
            let mut warm = self.warm.lock().unwrap();
            let recent = warm.is_some_and(|t| t.elapsed() < Duration::from_secs(IDLE_SECONDS - 20));
            if recent || self.job.lock().unwrap().running || !self.missing().is_empty() {
                return;
            }
            *warm = Some(Instant::now());
        }
        let engine = self.clone();
        std::thread::spawn(move || {
            let blank = skin::write_png(&vec![[255; 4]; skin::SIZE * skin::SIZE]).unwrap_or_default();
            // If this fails, the real job will report the error.
            let done = engine.request(&source(0, 1, false), &blank, |_| false).is_ok();
            *engine.warm.lock().unwrap() = done.then(Instant::now);
        });
    }

    pub fn start(&self, photo: Vec<u8>, seed: u32, steps: u32) -> Result<(), String> {
        let missing = self.missing();
        if !missing.is_empty() {
            return Err(format!("Missing files: {}. Run setup.cmd first.", missing.join(", ")));
        }
        let image = skin::read_png(&photo).map_err(|e| format!("Unreadable photo: {e}"))?;
        if image.width % 16 != 0 || image.height % 16 != 0 {
            return Err("Invalid photo size".into());
        }
        {
            let mut job = self.job.lock().unwrap();
            if job.running {
                return Err("A skin is already being made".into());
            }
            *job = Job { running: true, steps, ..Job::default() };
        }
        let engine = self.clone();
        std::thread::spawn(move || {
            let result = engine.run(&photo, seed, steps);
            *engine.warm.lock().unwrap() = result.is_ok().then(Instant::now);
            let mut job = engine.job.lock().unwrap();
            job.running = false;
            match result {
                Ok(png) => job.skin = Some(png),
                Err(_) if job.cancelled => {}
                Err(e) => job.error = Some(e),
            }
        });
        Ok(())
    }

    fn run(&self, photo: &[u8], seed: u32, steps: u32) -> Result<Vec<u8>, String> {
        let follow = |step: Option<u32>| {
            let mut job = self.job.lock().unwrap();
            job.step = step.unwrap_or(job.step);
            job.cancelled
        };
        let sheet = match self.request(&source(seed, steps, false), photo, follow) {
            // Graphics card busy (a game is open): slower, but needs 2.5 GB less.
            // The engine sometimes crashes in that case instead of saying so.
            Err(e) if matches!(e, Failure::Memory) || self.crashed() => self.request(&source(seed, steps, true), photo, follow),
            other => other,
        };
        let sheet = sheet.map_err(|e| match e {
            _ if self.crashed() => "The engine crashed. Close any open games, then try again.".into(),
            Failure::Memory => "Not enough graphics memory. Close any open games, then try again.".into(),
            Failure::Other(e) => e,
        })?;
        skin::write_png(&skin::extract(&skin::read_png(&sheet)?)?)
    }

    /// True if the engine died by itself, not if it was stopped by a cancel.
    fn crashed(&self) -> bool {
        // The connection can break just before Windows reports the end of the process.
        std::thread::sleep(Duration::from_millis(300));
        self.server.lock().unwrap().as_mut().is_some_and(|s| !s.alive())
    }

    fn address(&self) -> Result<Address, String> {
        let mut server = self.server.lock().unwrap();
        if !server.as_mut().is_some_and(Server::alive) {
            *server = None;
            *server = Some(Server::spawn(&self.root, REQUIRED[0])?);
        }
        Ok(server.as_ref().unwrap().address.clone())
    }

    /// Runs a script and waits for the image. `follow` receives the step and says whether to cancel.
    fn request(&self, source: &str, photo: &[u8], follow: impl Fn(Option<u32>) -> bool) -> Result<Vec<u8>, Failure> {
        let address = self.address()?;
        let inputs = json!({ "photo": { "type": "bytes", "value": STANDARD.encode(photo) } });
        let job = address.call("POST", "/sdcpp/v1/dgl/jobs", Some(&json!({ "source": source, "inputs": inputs })))?;
        let path = job["poll_url"].as_str().ok_or("unexpected answer from the engine".to_string())?.to_string();
        let mut cancelled: Option<Instant> = None;
        loop {
            let state = address.call("GET", &path, None)?;
            match state["status"].as_str() {
                Some("completed") => {
                    let data = state["result"]["media"][0]["b64_json"].as_str().ok_or("The engine returned no image".to_string())?;
                    return Ok(STANDARD.decode(data).map_err(|e| e.to_string())?);
                }
                Some("failed") if state["error"]["code"] == "out_of_memory" => return Err(Failure::Memory),
                Some("failed" | "cancelled") => {
                    let detail = state["error"]["message"].as_str().unwrap_or("no details");
                    return Err(Failure::Other(format!("The engine stopped: {detail}")));
                }
                _ => {}
            }
            let stop = follow(sampling_step(&state));
            match cancelled {
                None if stop => {
                    let _ = address.call("POST", &format!("{path}/cancel"), None);
                    cancelled = Some(Instant::now());
                }
                Some(t) if t.elapsed() > Duration::from_secs(4) => {
                    *self.server.lock().unwrap() = None;
                    return Err(Failure::Other("Cancelled".into()));
                }
                _ => {}
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn cancel(&self) {
        let mut job = self.job.lock().unwrap();
        job.cancelled = job.running;
    }
}

/// The folder of the exe, or the project folder for an exe in target/<profile> (cargo run).
/// Never any other parent: someone else could have put their own engine there.
fn app_folder(exe: &Path) -> Option<&Path> {
    let folder = exe.parent()?;
    match folder.parent() {
        Some(target) if target.ends_with("target") && !folder.join(REQUIRED[0]).is_file() => target.parent(),
        _ => Some(folder),
    }
}

fn source(seed: u32, steps: u32, low_memory: bool) -> String {
    let script = SCRIPT.replacen("seed = 42", &format!("seed = {seed}"), 1).replacen("steps = 3", &format!("steps = {steps}"), 1);
    if low_memory {
        script.replace("family = \"flux2_klein\"", "family = \"flux2_klein\", params_backend = \"cpu\"")
    } else {
        script
    }
}

fn sampling_step(state: &Value) -> Option<u32> {
    let progress = &state["progress"];
    (progress["unit"] == "steps").then(|| progress["completed"].as_u64()).flatten().map(|n| n as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_values() {
        let script = source(7, 5, false);
        assert!(script.contains("    seed = 7\n") && script.contains("    steps = 5\n"));
        assert!(!script.contains("params_backend"));
        assert_eq!(source(7, 5, true).matches("params_backend = \"cpu\"").count(), 2);
    }

    #[test]
    fn engine_is_not_searched_in_other_parents() {
        let folder = |exe| app_folder(Path::new(exe)).unwrap();
        assert_eq!(folder("C:/apps/skinkiln/skinkiln.exe"), Path::new("C:/apps/skinkiln"));
        assert_eq!(folder("C:/code/skinkiln/target/release/skinkiln.exe"), Path::new("C:/code/skinkiln"));
    }

    #[test]
    fn progress() {
        assert_eq!(sampling_step(&json!({ "progress": { "unit": "steps", "completed": 2 } })), Some(2));
        assert_eq!(sampling_step(&json!({ "progress": { "unit": null, "completed": null } })), None);
    }
}
