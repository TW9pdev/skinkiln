#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod engine;
mod server;
mod skin;

use engine::Engine;
use serde_json::json;
use std::io::Read;
use tiny_http::{Header, Method, Request, Response, Server};

const PAGE: &str = include_str!("../ui/index.html");
const LOGO: &[u8] = include_bytes!("../assets/logo.png");
/// The page only talks to the app, and no other site can show it in a frame.
const POLICY: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
    img-src 'self' data: blob:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const MAX_BODY: u64 = 8 * 1024 * 1024;

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [cmd, sheet, out] = args.as_slice() {
        if cmd == "--extract" {
            let bytes = std::fs::read(sheet).map_err(|e| e.to_string())?;
            let png = skin::write_png(&skin::extract(&skin::read_png(&bytes)?)?)?;
            return std::fs::write(out, png).map_err(|e| e.to_string());
        }
    }
    let engine = Engine::locate()?;
    engine.warm_up();
    // --serve PORT: no window, use the app from a browser.
    if let [cmd, port] = args.as_slice() {
        if cmd == "--serve" {
            let port = port.parse().map_err(|_| "invalid port")?;
            let (server, port) = listen(port)?;
            serve(server, port, engine);
            return Ok(());
        }
    }
    let (server, port) = listen(0)?;
    let worker = engine.clone();
    std::thread::spawn(move || serve(server, port, worker));
    window(port).inspect_err(|e| show_error(e))
}

/// The app has no console: without this box, a double-click would do nothing at all.
fn show_error(error: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(error), wide("Skinkiln"));
    // On its own thread: closing the failed window leaves a quit message here, which would close the box at once.
    let show = move || unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR) };
    let _ = std::thread::spawn(show).join();
}

fn listen(port: u16) -> Result<(Server, u16), String> {
    let server = Server::http(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    let port = server.server_addr().to_ip().ok_or("invalid local address")?.port();
    Ok((server, port))
}

fn window(port: u16) -> Result<(), String> {
    use tao::{dpi::LogicalSize, event::{Event, WindowEvent}, event_loop::{ControlFlow, EventLoop}, platform::windows::IconExtWindows, window::{Icon, WindowBuilder}};

    let events = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("Skinkiln")
        // Resource 1 is the icon embedded by build.rs.
        .with_window_icon(Icon::from_resource(1, None).ok())
        .with_inner_size(LogicalSize::new(980.0, 720.0))
        .with_min_inner_size(LogicalSize::new(380.0, 560.0))
        .build(&events)
        .map_err(|e| e.to_string())?;
    let profile = std::env::temp_dir().join("skinkiln-webview");
    let mut context = wry::WebContext::new(Some(profile));
    let webview = wry::WebViewBuilder::new_with_web_context(&mut context)
        .with_url(format!("http://127.0.0.1:{port}/"))
        .build(&window)
        .map_err(|e| format!("Skinkiln could not open its window. It needs Microsoft Edge WebView2.\n\n\
            Install it from https://developer.microsoft.com/microsoft-edge/webview2/ (Evergreen Bootstrapper), then start Skinkiln again.\n\n\
            Details: {e}"))?;
    events.run(move |event, _, flow| {
        let _keep = (&webview, &window);
        *flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            *flow = ControlFlow::Exit;
        }
    })
}

fn serve(server: Server, port: u16, engine: Engine) {
    for request in server.incoming_requests() {
        handle(request, port, &engine);
    }
}

fn header<'a>(request: &'a Request, name: &'static str) -> Option<&'a str> {
    request.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str())
}

fn reply(request: Request, status: u16, mime: &str, body: Vec<u8>) {
    let mut response = Response::from_data(body).with_status_code(status);
    for (name, value) in [
        ("Content-Type", mime),
        ("Cache-Control", "no-store"),
        ("Content-Security-Policy", POLICY),
        ("X-Content-Type-Options", "nosniff"),
        ("Cross-Origin-Resource-Policy", "same-origin"),
    ] {
        response.add_header(Header::from_bytes(name, value).unwrap());
    }
    let _ = request.respond(response);
}

fn reply_json(request: Request, status: u16, value: serde_json::Value) {
    reply(request, status, "application/json", value.to_string().into_bytes());
}

fn handle(mut request: Request, port: u16, engine: &Engine) {
    // Another site open in the browser must not be able to drive the app.
    let host = format!("127.0.0.1:{port}");
    let origin = format!("http://{host}");
    let other_site = header(&request, "Origin").is_some_and(|o| o != origin)
        || header(&request, "Sec-Fetch-Site").is_some_and(|s| s != "same-origin" && s != "none");
    if header(&request, "Host") != Some(&host) || other_site {
        return reply(request, 403, "text/plain", b"forbidden".to_vec());
    }
    let url = request.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let number = |name: &str| {
        query.split('&').filter_map(|p| p.split_once('=')).find(|(k, _)| *k == name).and_then(|(_, v)| v.parse::<u32>().ok())
    };
    match (request.method().clone(), path) {
        (Method::Get, "/") => reply(request, 200, "text/html; charset=utf-8", PAGE.into()),
        (Method::Get, "/logo.png") => reply(request, 200, "image/png", LOGO.into()),
        (Method::Get, "/api/status") => {
            let missing = engine.missing();
            let status = {
                let job = engine.job.lock().unwrap();
                json!({
                    "running": job.running, "step": job.step, "steps": job.steps, "error": job.error,
                    "ready": job.skin.is_some(), "missing": missing,
                })
            };
            reply_json(request, 200, status)
        }
        (Method::Get, "/api/skin.png") => {
            let skin = engine.job.lock().unwrap().skin.clone();
            match skin {
                Some(png) => reply(request, 200, "image/png", png),
                None => reply(request, 404, "text/plain", b"no skin yet".to_vec()),
            }
        }
        (Method::Post, "/api/generate") => {
            let seed = number("seed").unwrap_or(42) & 0x7fff_ffff;
            let steps = number("steps").unwrap_or(engine::STEPS).clamp(1, 50);
            let mut photo = Vec::new();
            let read = request.as_reader().take(MAX_BODY + 1).read_to_end(&mut photo);
            if read.is_err() || photo.len() as u64 > MAX_BODY {
                return reply_json(request, 413, json!({ "error": "Photo too large" }));
            }
            match engine.start(photo, seed, steps) {
                Ok(()) => reply_json(request, 202, json!({ "ok": true })),
                Err(e) => reply_json(request, 400, json!({ "error": e })),
            }
        }
        (Method::Post, "/api/warm") => {
            engine.warm_up();
            reply_json(request, 200, json!({ "ok": true }))
        }
        (Method::Post, "/api/cancel") => {
            engine.cancel();
            reply_json(request, 200, json!({ "ok": true }))
        }
        _ => reply(request, 404, "text/plain", b"not found".to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Sends a raw request to a real server and returns the whole answer.
    fn ask(line: &str, host: Option<&str>, headers: &str, body: &[u8]) -> String {
        let (server, port) = listen(0).unwrap();
        std::thread::spawn(move || serve(server, port, Engine::empty()));
        let own = format!("127.0.0.1:{port}");
        let host = host.unwrap_or(&own);
        let headers = headers.replace("OWN", &own);
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let head = format!("{line} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n", body.len());
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(body).unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        String::from_utf8_lossy(&answer).into_owned()
    }

    fn status(answer: &str) -> &str {
        answer.split(' ').nth(1).unwrap()
    }

    #[test]
    fn the_app_page_is_served_with_its_policy() {
        let answer = ask("GET /", None, "Sec-Fetch-Site: none\r\n", b"");
        assert_eq!(status(&answer), "200");
        assert!(answer.contains("frame-ancestors 'none'") && answer.contains("nosniff"));
        assert_eq!(status(&ask("GET /api/status", None, "Origin: http://OWN\r\nSec-Fetch-Site: same-origin\r\n", b"")), "200");
        assert_eq!(status(&ask("GET /../Cargo.toml", None, "", b"")), "404");
    }

    #[test]
    fn other_sites_are_refused() {
        assert_eq!(status(&ask("GET /", Some("evil.test"), "", b"")), "403");
        for headers in ["Origin: http://evil.test\r\n", "Origin: null\r\n", "Sec-Fetch-Site: cross-site\r\n", "Sec-Fetch-Site: same-site\r\n"] {
            assert_eq!(status(&ask("POST /api/cancel", None, headers, b"")), "403", "{headers}");
        }
    }

    #[test]
    fn bad_photos_are_refused() {
        assert_eq!(status(&ask("POST /api/generate", None, "", &vec![0; MAX_BODY as usize + 1])), "413");
        let answer = ask("POST /api/generate", None, "", b"not a photo");
        assert!(status(&answer) == "400" && answer.contains("Run setup.cmd"), "{answer}");
    }
}
