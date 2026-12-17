//! Web requests for the online features (`Services::fetch`) through the system's `curl`: part of
//! Windows 10 (1803) and later (`System32\curl.exe`), macOS (`/usr/bin/curl`) and nearly every
//! Linux and BSD desktop. Using it adds no TLS stack to Doc4Me, and curl follows the system's
//! certificates and the `HTTPS_PROXY` setting. Requests are `https` only (redirects too), time
//! out, and their answers are capped in size while they are read.

use std::fs::OpenOptions;
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::mpsc;

use doc4me_ui_egui::net::{FetchAnswer, FetchRequest, HttpMethod};

/// The `Services::fetch` hook.
pub type Hook = Box<dyn Fn(FetchRequest) -> mpsc::Receiver<FetchAnswer>>;

/// Longest a request may take, seconds (a speech model download is the largest).
const MAX_SECONDS: &str = "1800";

pub fn hook(ctx: &egui::Context) -> Hook {
    let ctx = ctx.clone();
    Box::new(move |req| {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new().name("fetch".into()).spawn(move || {
            let _ = tx.send(fetch(&req));
            ctx.request_repaint();
        });
        if let Err(e) = spawned {
            log::warn!("fetch: {e}");
        }
        rx
    })
}

/// curl on this system, by absolute path.
fn curl() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        Some(root.join("System32").join("curl.exe")).filter(|p| p.is_file())
    }
    #[cfg(target_os = "macos")]
    {
        Some(PathBuf::from("/usr/bin/curl")).filter(|p| p.is_file())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::env::split_paths(&std::env::var_os("PATH")?).filter(|d| d.is_absolute()).map(|d| d.join("curl")).find(|p| p.is_file())
    }
}

/// The arguments for `req` (the address comes last, after `--`, so it can't be read as an option).
#[cfg(test)]
fn args(req: &FetchRequest) -> Vec<String> {
    let mut options = vec!["--silent", "--show-error"];
    if !req.capture_http_errors {
        options.push("--fail");
    }
    options.extend([
        "--location",
        "--max-redirs",
        "5",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "20",
        "--max-time",
        MAX_SECONDS,
    ]);
    let mut a = options.into_iter().map(str::to_string).collect::<Vec<_>>();
    a.extend(["--max-filesize".into(), req.max_bytes.to_string()]);
    a.extend([
        "--user-agent".into(),
        format!("Doc4Me/{} (+https://github.com/chatraweechai/doc4me)", doc4me_engine::build_info::version_or_commit()),
    ]);
    if let Some((content_type, _)) = &req.body {
        a.extend(["--header".into(), format!("Content-Type: {}", content_type.replace(['\r', '\n'], ""))]);
        a.extend(["--data-binary".into(), "@-".into()]);
    }
    a.extend(["--".into(), req.url.clone()]);
    a
}

/// A short-lived curl config file keeps OAuth tokens and private sharing URLs out of the process
/// command line. It is created with owner-only permissions on Unix and removed on every exit path.
struct CurlConfig {
    path: PathBuf,
    response_headers: Option<PathBuf>,
}

impl Drop for CurlConfig {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        if let Some(path) = &self.response_headers {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn curl_quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn curl_config(req: &FetchRequest) -> Result<CurlConfig, String> {
    if !doc4me_ui_egui::net::allowed(&req.url) {
        return Err("only https addresses can be used".into());
    }
    for (name, value) in &req.headers {
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') || value.bytes().any(|b| b.is_ascii_control()) {
            return Err("the request contains an invalid HTTP header".into());
        }
    }
    let user_agent = format!("Doc4Me/{} (+https://github.com/chatraweechai/doc4me)", doc4me_engine::build_info::version_or_commit());
    let follows_redirects = !req.headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("authorization"));
    let mut config = String::from("silent\nshow-error\n");
    if !req.capture_http_errors {
        config.push_str("fail\n");
    }
    if follows_redirects {
        config.push_str("location\n");
    }
    config.push_str("max-redirs = 5\nproto = \"=https\"\nproto-redir = \"=https\"\nconnect-timeout = 20\nmax-time = ");
    config.push_str(MAX_SECONDS);
    config.push('\n');
    config.push_str(&format!("max-filesize = {}\n", req.max_bytes));
    config.push_str(&format!("user-agent = {}\n", curl_quoted(&user_agent)));
    config.push_str(&format!("url = {}\n", curl_quoted(&req.url)));
    if let Some((content_type, _)) = &req.body {
        let content_type = content_type.replace(['\r', '\n'], "");
        config.push_str(&format!("header = {}\n", curl_quoted(&format!("Content-Type: {content_type}"))));
        config.push_str("data-binary = \"@-\"\n");
    }
    match req.method {
        HttpMethod::Get | HttpMethod::Post => {}
        HttpMethod::Put => config.push_str("request = \"PUT\"\n"),
        HttpMethod::Patch => config.push_str("request = \"PATCH\"\n"),
    }
    for (name, value) in &req.headers {
        config.push_str(&format!("header = {}\n", curl_quoted(&format!("{name}: {value}"))));
    }

    for _ in 0..8 {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|e| format!("couldn't create a private curl config: {e}"))?;
        let suffix = random.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let path = std::env::temp_dir().join(format!("doc4me-curl-{suffix}.conf"));
        let response_headers = (!follows_redirects).then(|| std::env::temp_dir().join(format!("doc4me-curl-{suffix}.headers")));
        if let Some(header_path) = &response_headers {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            options.mode(0o600);
            match options.open(header_path) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("couldn't create a private response header file: {e}")),
            }
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600);
        match options.open(&path) {
            Ok(mut file) => {
                let mut attempt_config = config.clone();
                if let Some(header_path) = &response_headers {
                    attempt_config.push_str(&format!("dump-header = {}\n", curl_quoted(&header_path.to_string_lossy())));
                }
                if let Err(e) = file.write_all(attempt_config.as_bytes()) {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    if let Some(header_path) = &response_headers {
                        let _ = std::fs::remove_file(header_path);
                    }
                    return Err(format!("couldn't write a private curl config: {e}"));
                }
                return Ok(CurlConfig { path, response_headers });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if let Some(header_path) = &response_headers {
                    let _ = std::fs::remove_file(header_path);
                }
                continue;
            }
            Err(e) => {
                if let Some(header_path) = &response_headers {
                    let _ = std::fs::remove_file(header_path);
                }
                return Err(format!("couldn't create a private curl config: {e}"));
            }
        }
    }
    Err("couldn't create a private curl config".into())
}

pub(crate) fn fetch(req: &FetchRequest) -> FetchAnswer {
    if !doc4me_ui_egui::net::allowed(&req.url) {
        return Err("only https addresses can be used".into());
    }
    let curl = curl().ok_or("the system's curl isn't installed (it is needed for online features)")?;
    let config = curl_config(req)?;
    let mut file = match &req.to_file {
        Some(path) => {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            options.mode(0o600);
            Some(options.open(path).map_err(|e| format!("couldn't create download {}: {e}", path.display()))?)
        }
        None => None,
    };
    let mut cmd = Command::new(&curl);
    cmd.arg("--config")
        .arg(&config.path)
        .stdin(if req.body.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        // No console window flashing up for curl.
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("couldn't start curl: {e}"))?;
    if let (Some((_, body)), Some(mut stdin)) = (&req.body, child.stdin.take()) {
        // A small body: written before reading the answer.
        let _ = stdin.write_all(body);
    }
    let mut stdout = child.stdout.take().ok_or("no output from curl")?;
    let mut body = Vec::new();
    let mut total = 0u64;
    let mut buf = vec![0u8; 64 << 10];
    let result = loop {
        let n = match stdout.read(&mut buf) {
            Ok(0) => break Ok(()),
            Ok(n) => n,
            Err(e) => break Err(format!("couldn't read the answer: {e}")),
        };
        total += n as u64;
        if total > req.max_bytes {
            break Err("the answer is larger than expected".into());
        }
        if let Some(p) = &req.progress {
            p.store(total, Ordering::Relaxed);
        }
        let chunk = &buf[..n];
        match &mut file {
            Some(f) => {
                if let Err(e) = f.write_all(chunk) {
                    break Err(format!("couldn't write the download: {e}"));
                }
            }
            None => body.extend_from_slice(chunk),
        }
    };
    if result.is_err() {
        let _ = child.kill();
    }
    let mut err = String::new();
    if let Some(mut e) = child.stderr.take() {
        let _ = e.by_ref().take(4096).read_to_string(&mut err);
    }
    let status = child.wait().map_err(|e| format!("curl: {e}"))?;
    result?;
    if !status.success() {
        let err = err.trim();
        return Err(if err.is_empty() { format!("the request failed ({status})") } else { err.chars().take(300).collect() });
    }
    if let Some(headers) = &config.response_headers
        && let Some((code, location)) = response_location(headers)
    {
        let Some(location) = location else { return Err(format!("the cloud service returned an HTTP redirect ({code}) without a download link")) };
        if req.body.is_some() {
            return Err("the cloud service redirected an authenticated upload request".into());
        }
        let target = url::Url::parse(&req.url)
            .and_then(|base| base.join(&location))
            .map_err(|e| format!("the cloud service returned an invalid download link: {e}"))?;
        if !doc4me_ui_egui::net::allowed(target.as_str()) {
            return Err("the cloud service redirected to an unsafe address".into());
        }
        drop(file.take());
        if let Some(path) = &req.to_file {
            let _ = std::fs::remove_file(path);
        }
        drop(config);
        if let Some(progress) = &req.progress {
            progress.store(0, Ordering::Relaxed);
        }
        let mut follow = FetchRequest::get(target.to_string(), req.max_bytes);
        follow.to_file = req.to_file.clone();
        follow.progress = req.progress.clone();
        return fetch(&follow);
    }
    if let Some(f) = file {
        f.sync_all().map_err(|e| format!("couldn't write the download: {e}"))?;
    }
    Ok(body)
}

/// Returns the final response status and its Location header, if any. Authenticated requests don't
/// follow redirects in curl: a redirect might otherwise forward a custom Authorization header.
fn response_location(path: &std::path::Path) -> Option<(u16, Option<String>)> {
    let headers = std::fs::read_to_string(path).ok()?;
    let mut status = None;
    let mut location = None;
    for line in headers.lines() {
        if let Some(code) = line.strip_prefix("HTTP/").and_then(|line| line.split_whitespace().nth(1)).and_then(|code| code.parse::<u16>().ok()) {
            status = Some(code);
            location = None;
        } else if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("location")
        {
            location = Some(value.trim().to_string());
        }
    }
    let status = status?;
    matches!(status, 301 | 302 | 303 | 307 | 308).then_some((status, location))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curl_is_asked_for_https_only_with_the_address_last() {
        let mut req = FetchRequest::get("https://api.openverse.org/v1/images/?q=-o", 1000);
        req.body = Some(("application/json\r\nX-Evil: 1".into(), b"{}".to_vec()));
        let a = args(&req);
        assert_eq!(a.last().map(String::as_str), Some("https://api.openverse.org/v1/images/?q=-o"));
        assert_eq!(a[a.len() - 2], "--");
        let at = |k: &str| a.iter().position(|x| x == k).map(|i| a[i + 1].as_str());
        assert_eq!(at("--proto"), Some("=https"));
        assert_eq!(at("--proto-redir"), Some("=https"));
        assert_eq!(at("--max-filesize"), Some("1000"));
        assert_eq!(at("--header"), Some("Content-Type: application/jsonX-Evil: 1"), "no header injection");
        assert!(fetch(&FetchRequest::get("http://example.com", 10)).is_err());
    }

    /// Against the real services, only with `DOC4ME_NET_TESTS=1` (CI has no network for them).
    #[test]
    fn real_requests_when_asked() {
        if std::env::var("DOC4ME_NET_TESTS").as_deref() != Ok("1") {
            return;
        }
        let json = fetch(&FetchRequest::get("https://api.openverse.org/v1/images/?q=cat&page_size=2", 1 << 20)).unwrap();
        assert!(doc4me_ui_egui::online_pictures::parse_results(&json).is_ok_and(|h| !h.is_empty()));
        assert!(fetch(&FetchRequest::get("https://api.openverse.org/v1/images/?q=cat&page_size=20", 100)).is_err(), "capped");
        let mut post = FetchRequest::get("https://httpbin.org/post", 1 << 20);
        post.body = Some(("application/json".into(), br#"{"a":1}"#.to_vec()));
        assert!(fetch(&post).is_ok_and(|b| String::from_utf8_lossy(&b).contains(r#"\"a\":1"#)));
    }
}
