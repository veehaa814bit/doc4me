//! Google Drive and OneDrive access for File › Open. OAuth uses the system browser, a loopback
//! callback and PKCE. The user supplies public client IDs; OAuth values aren't persisted in
//! preferences. A Google Desktop client secret may be included at build time for token exchange.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use base64::Engine;
use doc4me_ui_egui::cloud_drive::{
    CloudDriveAction, CloudDriveAnswer, CloudDriveHook, CloudDriveRequest, CloudDriveResponse, CloudFile, CloudProvider, google_drive_scope,
};
use doc4me_ui_egui::net::{FetchRequest, HttpMethod};
use serde_json::Value;
use sha2::{Digest, Sha256};
use url::Url;

const MAX_DOCUMENT_BYTES: u64 = 128 * 1024 * 1024;
const MAX_API_BYTES: u64 = 2 * 1024 * 1024;
const OAUTH_TIMEOUT: Duration = Duration::from_secs(300);
const GOOGLE_CLIENT_SECRET: &str = match option_env!("DOC4ME_DESKTOP_GOOGLE_DRIVE_CLIENT_SECRET") {
    Some(value) => value,
    None => "",
};
const GOOGLE_DOC: &str = "application/vnd.google-apps.document";
const GOOGLE_DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const MICROSOFT_AUTHORIZE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
const MICROSOFT_TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";

struct OAuthToken {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: Instant,
    client_id: String,
    scope: String,
    write_access: bool,
}

#[derive(Default)]
struct Manager {
    tokens: Mutex<HashMap<CloudProvider, OAuthToken>>,
}

pub fn hook(ctx: &egui::Context) -> CloudDriveHook {
    let manager = Arc::new(Manager::default());
    let ctx = ctx.clone();
    Box::new(move |request| {
        let (tx, rx) = mpsc::channel();
        let worker = manager.clone();
        let repaint = ctx.clone();
        if let Err(error) = std::thread::Builder::new().name("cloud-drive".into()).spawn(move || {
            let _ = tx.send(worker.run(request));
            repaint.request_repaint();
        }) {
            log::warn!("couldn't start cloud file request: {error}");
        }
        rx
    })
}

impl Manager {
    fn run(&self, request: CloudDriveRequest) -> CloudDriveAnswer {
        match &request.action {
            CloudDriveAction::List(provider) => {
                let provider = *provider;
                let client_id = client_id(provider, &request)?;
                let token = self.access_token(provider, client_id, false)?;
                let files = match provider {
                    CloudProvider::GoogleDrive => google_files(&token)?,
                    CloudProvider::OneDrive => onedrive_files(&token)?,
                };
                Ok(CloudDriveResponse::Files { provider, files })
            }
            CloudDriveAction::Download(file) => {
                let provider = file.provider;
                let client_id = client_id(provider, &request)?;
                let token = self.access_token(provider, client_id, false)?;
                let (name, bytes, target) = match provider {
                    CloudProvider::GoogleDrive => {
                        let (name, bytes) = google_download(&token, &file.id, file.mime_type.as_deref(), Some(&file.name), None)?;
                        (name, bytes, file.clone())
                    }
                    CloudProvider::OneDrive => onedrive_download_item(&token, file)?,
                };
                Ok(CloudDriveResponse::Document { name, bytes, target: Some(target) })
            }
            CloudDriveAction::OpenLink(link) => open_link(self, &request, link),
            CloudDriveAction::Save { file, name, bytes } => {
                let provider = file.provider;
                let client_id = client_id(provider, &request)?;
                let token = self.access_token(provider, client_id, true)?;
                let target = match provider {
                    CloudProvider::GoogleDrive => google_upload(&token, file, name, bytes)?,
                    CloudProvider::OneDrive => onedrive_upload(&token, file, name, bytes)?,
                };
                Ok(CloudDriveResponse::Saved { target })
            }
        }
    }

    fn access_token(&self, provider: CloudProvider, client_id: &str, write_access: bool) -> Result<String, String> {
        let client_id = validate_client_id(provider, client_id)?;
        let refresh = {
            let tokens = self.tokens.lock().map_err(|_| "OAuth token storage is unavailable".to_string())?;
            if let Some(token) = tokens.get(&provider)
                && token.client_id == client_id
                && (!write_access || token.write_access)
                && token.expires_at > Instant::now() + Duration::from_secs(30)
            {
                return Ok(token.access_token.clone());
            }
            tokens.get(&provider).and_then(|token| {
                (token.client_id == client_id && (!write_access || token.write_access))
                    .then(|| token.refresh_token.clone().map(|refresh| (refresh, token.scope.clone())))
                    .flatten()
            })
        };

        if let Some((refresh_token, scope)) = refresh
            && let Ok(token) = refresh_access_token(provider, &client_id, &refresh_token, &scope)
        {
            let access = token.access_token.clone();
            self.tokens.lock().map_err(|_| "OAuth token storage is unavailable".to_string())?.insert(provider, token);
            return Ok(access);
        }

        let token = authorize(provider, &client_id, write_access)?;
        let access = token.access_token.clone();
        self.tokens.lock().map_err(|_| "OAuth token storage is unavailable".to_string())?.insert(provider, token);
        Ok(access)
    }
}

fn client_id(provider: CloudProvider, request: &CloudDriveRequest) -> Result<&str, String> {
    match provider {
        CloudProvider::GoogleDrive => Ok(&request.google_client_id),
        CloudProvider::OneDrive => Ok(&request.onedrive_client_id),
    }
}

fn validate_client_id(provider: CloudProvider, client_id: &str) -> Result<String, String> {
    let client_id = client_id.trim();
    if client_id.is_empty() {
        let provider_name = match provider {
            CloudProvider::GoogleDrive => "Google Drive",
            CloudProvider::OneDrive => "OneDrive",
        };
        return Err(format!("Enter a {provider_name} OAuth client ID in File › Options › Trust Center before opening private files."));
    }
    if client_id.len() > 1024 || client_id.chars().any(char::is_control) {
        return Err("The OAuth client ID is not valid.".into());
    }
    Ok(client_id.to_string())
}

fn authorize(provider: CloudProvider, client_id: &str, write_access: bool) -> Result<OAuthToken, String> {
    let (listener4, listener6, redirect_uri) = loopback(provider)?;
    let verifier = random_url_token(32)?;
    let state = random_url_token(32)?;
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let scope = match provider {
        CloudProvider::GoogleDrive => google_drive_scope(write_access).to_string(),
        CloudProvider::OneDrive if write_access => "openid profile offline_access https://graph.microsoft.com/Files.ReadWrite".to_string(),
        CloudProvider::OneDrive => "openid profile offline_access https://graph.microsoft.com/Files.Read".to_string(),
    };
    let mut auth = Url::parse(match provider {
        CloudProvider::GoogleDrive => "https://accounts.google.com/o/oauth2/v2/auth",
        CloudProvider::OneDrive => MICROSOFT_AUTHORIZE_URL,
    })
    .map_err(|e| format!("couldn't prepare OAuth sign-in: {e}"))?;
    {
        let mut query = auth.query_pairs_mut();
        query
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", &scope)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state);
        match provider {
            CloudProvider::GoogleDrive => {
                query.append_pair("access_type", "offline").append_pair("prompt", "consent");
            }
            CloudProvider::OneDrive => {
                query.append_pair("response_mode", "query").append_pair("prompt", "select_account");
            }
        }
    }
    open::that(auth.as_str()).map_err(|e| format!("couldn't open the system browser for OAuth sign-in: {e}"))?;
    let code = wait_for_callback(&listener4, listener6.as_ref(), &state)?;
    exchange_code(provider, client_id, &redirect_uri, &code, &verifier, &scope, write_access)
}

fn loopback(provider: CloudProvider) -> Result<(TcpListener, Option<TcpListener>, String), String> {
    let listener4 = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("couldn't start the local OAuth callback: {e}"))?;
    let port = listener4.local_addr().map_err(|e| format!("couldn't read the local OAuth port: {e}"))?.port();
    let listener6 = TcpListener::bind(("::1", port)).ok();
    listener4.set_nonblocking(true).map_err(|e| format!("couldn't prepare the local OAuth callback: {e}"))?;
    if let Some(listener) = &listener6 {
        listener.set_nonblocking(true).map_err(|e| format!("couldn't prepare the local OAuth callback: {e}"))?;
    }
    let redirect = match provider {
        CloudProvider::GoogleDrive => format!("http://127.0.0.1:{port}"),
        CloudProvider::OneDrive => format!("http://localhost:{port}"),
    };
    Ok((listener4, listener6, redirect))
}

fn random_url_token(bytes: usize) -> Result<String, String> {
    let mut data = vec![0u8; bytes];
    getrandom::fill(&mut data).map_err(|e| format!("couldn't create a secure OAuth request: {e}"))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(data))
}

fn wait_for_callback(listener4: &TcpListener, listener6: Option<&TcpListener>, expected_state: &str) -> Result<String, String> {
    let deadline = Instant::now() + OAUTH_TIMEOUT;
    loop {
        if let Some(result) = accept_callback(listener4, expected_state)? {
            return result;
        }
        if let Some(listener) = listener6
            && let Some(result) = accept_callback(listener, expected_state)?
        {
            return result;
        }
        if Instant::now() >= deadline {
            return Err("OAuth sign-in timed out. Try connecting again.".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn accept_callback(listener: &TcpListener, expected_state: &str) -> Result<Option<Result<String, String>>, String> {
    let (mut stream, _) = match listener.accept() {
        Ok(accepted) => accepted,
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(None),
        Err(e) => return Err(format!("OAuth callback failed: {e}")),
    };
    // On Windows, an accepted socket can inherit the listener's non-blocking mode. Read the
    // callback on a blocking stream with a short timeout, and collect the full HTTP header: the
    // browser may deliver it in more than one packet. Browsers and local proxies can also open a
    // connection without sending an HTTP request; ignore that probe and keep waiting for OAuth.
    stream
        .set_nonblocking(false)
        .map_err(|e| format!("couldn't prepare the OAuth callback: {e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| format!("couldn't set the OAuth callback timeout: {e}"))?;
    let mut request = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    loop {
        let count = match stream.read(&mut chunk) {
            Ok(count) => count,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) => return Ok(None),
            Err(e) => return Err(format!("couldn't read the OAuth callback: {e}")),
        };
        if count == 0 {
            break;
        }
        if request.len() + count > 16 * 1024 {
            reply_to_browser(&mut stream, false);
            return Err("OAuth callback request was too large.".into());
        }
        request.extend_from_slice(&chunk[..count]);
        if request.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    let request = String::from_utf8_lossy(&request);
    let target = request.lines().next().and_then(|line| line.split_whitespace().nth(1)).unwrap_or("");
    let callback = match Url::parse(&format!("http://localhost{target}")) {
        Ok(url) if url.path() == "/" => url,
        _ => {
            reply_to_browser(&mut stream, false);
            return Ok(None);
        }
    };
    let values: HashMap<String, String> = callback.query_pairs().into_owned().collect();
    if values.get("state").map(String::as_str) != Some(expected_state) {
        reply_to_browser(&mut stream, false);
        return Ok(None);
    }
    if let Some(error) = values.get("error") {
        reply_to_browser(&mut stream, false);
        let detail = values.get("error_description").map(String::as_str).unwrap_or(error);
        return Ok(Some(Err(format!("OAuth sign-in was declined or failed: {}", detail.chars().take(240).collect::<String>()))));
    }
    let Some(code) = values.get("code").filter(|code| !code.is_empty()) else {
        reply_to_browser(&mut stream, false);
        return Ok(Some(Err("OAuth sign-in did not return an authorization code.".into())));
    };
    reply_to_browser(&mut stream, true);
    Ok(Some(Ok(code.clone())))
}

fn reply_to_browser(stream: &mut TcpStream, success: bool) {
    let body = if success {
        "<html><body><h2>Sign-in complete</h2><p>Return to Doc4Me.</p></body></html>"
    } else {
        "<html><body><h2>Sign-in was not completed</h2><p>Return to Doc4Me.</p></body></html>"
    };
    let response =
        format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
    let _ = stream.write_all(response.as_bytes());
}

fn exchange_code(
    provider: CloudProvider,
    client_id: &str,
    redirect_uri: &str,
    code: &str,
    verifier: &str,
    scope: &str,
    write_access: bool,
) -> Result<OAuthToken, String> {
    let endpoint = token_endpoint(provider);
    let mut fields = vec![
        ("client_id", client_id),
        ("code", code),
        ("code_verifier", verifier),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect_uri),
    ];
    if provider == CloudProvider::GoogleDrive && !GOOGLE_CLIENT_SECRET.is_empty() {
        fields.push(("client_secret", GOOGLE_CLIENT_SECRET));
    }
    if provider == CloudProvider::OneDrive {
        fields.push(("scope", scope));
    }
    let value = post_form(endpoint, &fields)?;
    token_from_response(value, provider, client_id, scope, write_access, None)
}

fn refresh_access_token(provider: CloudProvider, client_id: &str, refresh_token: &str, scope: &str) -> Result<OAuthToken, String> {
    let mut fields = vec![("client_id", client_id), ("refresh_token", refresh_token), ("grant_type", "refresh_token")];
    if provider == CloudProvider::GoogleDrive && !GOOGLE_CLIENT_SECRET.is_empty() {
        fields.push(("client_secret", GOOGLE_CLIENT_SECRET));
    }
    if provider == CloudProvider::OneDrive {
        fields.push(("scope", scope));
    }
    let value = post_form(token_endpoint(provider), &fields)?;
    let write_access = match provider {
        CloudProvider::GoogleDrive => scope
            .split_ascii_whitespace()
            .any(|granted| granted == "https://www.googleapis.com/auth/drive"),
        CloudProvider::OneDrive => scope.split_ascii_whitespace().any(|granted| granted.ends_with("/Files.ReadWrite")),
    };
    token_from_response(value, provider, client_id, scope, write_access, Some(refresh_token))
}

fn token_endpoint(provider: CloudProvider) -> &'static str {
    match provider {
        CloudProvider::GoogleDrive => "https://oauth2.googleapis.com/token",
        CloudProvider::OneDrive => MICROSOFT_TOKEN_URL,
    }
}

fn post_form(endpoint: &str, fields: &[(&str, &str)]) -> Result<Value, String> {
    let mut form = url::form_urlencoded::Serializer::new(String::new());
    for (key, value) in fields {
        form.append_pair(key, value);
    }
    let mut request = FetchRequest::get(endpoint, MAX_API_BYTES);
    request.method = HttpMethod::Post;
    request.body = Some(("application/x-www-form-urlencoded".into(), form.finish().into_bytes()));
    request.capture_http_errors = true;
    request.headers.push(("Accept".into(), "application/json".into()));
    let bytes = crate::fetch::fetch(&request).map_err(|e| format!("OAuth token request failed: {e}"))?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|e| format!("OAuth returned an unreadable response: {e}"))?;
    if let Some(message) = value.get("error_description").and_then(Value::as_str).or_else(|| value.get("error").and_then(Value::as_str)) {
        return Err(format!("OAuth token request failed: {}", message.chars().take(240).collect::<String>()));
    }
    Ok(value)
}

fn token_from_response(
    value: Value,
    provider: CloudProvider,
    client_id: &str,
    scope: &str,
    write_access: bool,
    old_refresh: Option<&str>,
) -> Result<OAuthToken, String> {
    let access_token =
        value.get("access_token").and_then(Value::as_str).filter(|token| !token.is_empty()).ok_or("OAuth did not return an access token")?;
    let refresh_token = value
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_string)
        .or_else(|| old_refresh.map(str::to_string));
    let expires = value.get("expires_in").and_then(Value::as_u64).unwrap_or(3600).clamp(60, 24 * 60 * 60);
    let granted_scope = value.get("scope").and_then(Value::as_str).unwrap_or(scope).to_string();
    let granted_write_access = match provider {
        CloudProvider::GoogleDrive => granted_scope
            .split_ascii_whitespace()
            .any(|granted| granted == "https://www.googleapis.com/auth/drive"),
        CloudProvider::OneDrive => granted_scope.split_ascii_whitespace().any(|granted| granted.ends_with("/Files.ReadWrite")),
    };
    if write_access && !granted_write_access {
        let message = match provider {
            CloudProvider::GoogleDrive => "Google did not grant Drive write access. Try signing in again and allow the requested permission.",
            CloudProvider::OneDrive => "Microsoft did not grant OneDrive write access. Try signing in again and allow the requested permission.",
        };
        return Err(message.into());
    }
    Ok(OAuthToken {
        access_token: access_token.to_string(),
        refresh_token,
        expires_at: Instant::now() + Duration::from_secs(expires),
        client_id: client_id.to_string(),
        scope: granted_scope,
        write_access: granted_write_access,
    })
}

fn open_link(manager: &Manager, request: &CloudDriveRequest, link: &str) -> CloudDriveAnswer {
    let url = parse_cloud_url(link)?;
    let provider = provider_for_url(&url).ok_or("Use a Google Drive or OneDrive document link.")?;
    match provider {
        CloudProvider::GoogleDrive => {
            let (id, resource_key) = google_id(&url)?;
            if let Ok(bytes) = google_public_download(&id, resource_key.as_deref())
                && !looks_like_html(&bytes)
            {
                let name = infer_document_name(name_hint(&url), &bytes, "GoogleDrive")?;
                let target = google_link_target(&id, &name, resource_key.as_deref(), url.host_str() == Some("docs.google.com"));
                return Ok(CloudDriveResponse::Document { name, bytes, target: Some(target) });
            }
            let client_id = client_id(provider, request)?;
            let token = manager.access_token(provider, client_id, false)?;
            let (name, bytes) = google_download(&token, &id, None, None, resource_key.as_deref())?;
            let target = google_link_target(&id, &name, resource_key.as_deref(), url.host_str() == Some("docs.google.com"));
            Ok(CloudDriveResponse::Document { name, bytes, target: Some(target) })
        }
        CloudProvider::OneDrive => {
            if let Ok(bytes) = onedrive_public_download(&url)
                && !looks_like_html(&bytes)
            {
                let name = infer_document_name(name_hint(&url), &bytes, "OneDrive")?;
                let target = CloudFile {
                    provider: CloudProvider::OneDrive,
                    id: String::new(),
                    name: name.clone(),
                    remote_name: name.clone(),
                    mime_type: None,
                    parent_id: None,
                    drive_id: None,
                    e_tag: None,
                    version: None,
                    resource_key: None,
                    share_url: Some(url.to_string()),
                };
                return Ok(CloudDriveResponse::Document { name, bytes, target: Some(target) });
            }
            let client_id = client_id(provider, request)?;
            let token = manager.access_token(provider, client_id, true)?;
            let (name, bytes, target) = onedrive_download_share(&token, url.as_str())?;
            Ok(CloudDriveResponse::Document { name, bytes, target: Some(target) })
        }
    }
}

fn parse_cloud_url(link: &str) -> Result<Url, String> {
    let link = link.trim();
    if link.len() > 8192 {
        return Err("The cloud link is too long.".into());
    }
    let has_scheme =
        link.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://")) || link.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("http://"));
    let normalized = if has_scheme { link.to_string() } else { format!("https://{link}") };
    let mut url = Url::parse(&normalized).map_err(|_| "Enter a valid Google Drive or OneDrive link.".to_string())?;
    if url.scheme() != "https" {
        return Err("Cloud links must use HTTPS.".into());
    }
    if !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return Err("Cloud links cannot contain a username, password, or custom port.".into());
    }
    url.set_fragment(None);
    if provider_for_url(&url).is_none() {
        return Err("Use a Google Drive or OneDrive document link.".into());
    }
    Ok(url)
}

fn provider_for_url(url: &Url) -> Option<CloudProvider> {
    let host = url.host_str()?.to_ascii_lowercase();
    if matches!(host.as_str(), "drive.google.com" | "docs.google.com") {
        Some(CloudProvider::GoogleDrive)
    } else if host == "1drv.ms" || host == "onedrive.live.com" || host.ends_with(".sharepoint.com") {
        Some(CloudProvider::OneDrive)
    } else {
        None
    }
}

fn google_id(url: &Url) -> Result<(String, Option<String>), String> {
    if url.host_str() == Some("docs.google.com") && !url.path().starts_with("/document/") {
        return Err("Doc4Me can open Google Docs documents, but not Google Sheets or Slides.".into());
    }
    let segments: Vec<_> = url.path_segments().into_iter().flatten().collect();
    let path_id = segments.windows(2).find(|pair| pair[0] == "d").map(|pair| pair[1].to_string());
    let id = path_id
        .or_else(|| url.query_pairs().find(|(key, _)| key == "id").map(|(_, value)| value.into_owned()))
        .ok_or("The Google Drive link doesn't contain a supported file ID.")?;
    if id.is_empty() || id.len() > 512 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) {
        return Err("The Google Drive link doesn't contain a supported file ID.".into());
    }
    let resource_key = url.query_pairs().find(|(key, _)| key == "resourcekey").map(|(_, value)| value.into_owned());
    Ok((id, resource_key))
}

fn google_link_target(id: &str, name: &str, resource_key: Option<&str>, native_doc: bool) -> CloudFile {
    let remote_name = if native_doc && name.to_ascii_lowercase().ends_with(".docx") { name[..name.len() - 5].to_string() } else { name.to_string() };
    let mut parser_name = name.to_string();
    if native_doc && !parser_name.to_ascii_lowercase().ends_with(".docx") {
        parser_name.push_str(".docx");
    }
    CloudFile {
        provider: CloudProvider::GoogleDrive,
        id: id.to_string(),
        name: parser_name,
        remote_name,
        mime_type: native_doc.then(|| GOOGLE_DOC.to_string()),
        parent_id: None,
        drive_id: None,
        e_tag: None,
        version: None,
        resource_key: resource_key.map(str::to_string),
        share_url: None,
    }
}

fn google_public_download(id: &str, resource_key: Option<&str>) -> Result<Vec<u8>, String> {
    let mut url = Url::parse(&format!("https://drive.usercontent.google.com/download?id={}&export=download&authuser=0&confirm=t", query_escape(id)))
        .map_err(|e| format!("couldn't prepare the Google Drive download: {e}"))?;
    if let Some(key) = resource_key {
        url.query_pairs_mut().append_pair("resourcekey", key);
    }
    let req = FetchRequest::get(url.as_str(), MAX_DOCUMENT_BYTES);
    crate::fetch::fetch(&req)
}

fn google_files(token: &str) -> Result<Vec<CloudFile>, String> {
    let q = "trashed = false and mimeType != 'application/vnd.google-apps.folder'";
    let url = format!(
        "https://www.googleapis.com/drive/v3/files?pageSize=100&orderBy=modifiedTime%20desc&fields=files(id,name,mimeType,parents,version)&q={}",
        query_escape(q)
    );
    let value = get_json(&url, token, &[])?;
    let files = value
        .get("files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let id = file.get("id")?.as_str()?.to_string();
            let mime = file.get("mimeType").and_then(Value::as_str).map(str::to_string);
            let remote_name = file.get("name")?.as_str()?.to_string();
            let mut name = remote_name.clone();
            if mime.as_deref() == Some(GOOGLE_DOC) && !name.to_ascii_lowercase().ends_with(".docx") {
                name.push_str(".docx");
            }
            (mime.as_deref() == Some(GOOGLE_DOC) || supported_name(&name)).then_some(CloudFile {
                provider: CloudProvider::GoogleDrive,
                id,
                name,
                remote_name,
                mime_type: mime,
                parent_id: file
                    .get("parents")
                    .and_then(Value::as_array)
                    .and_then(|parents| parents.first())
                    .and_then(Value::as_str)
                    .map(str::to_string),
                drive_id: None,
                e_tag: None,
                version: file.get("version").and_then(Value::as_str).map(str::to_string),
                resource_key: None,
                share_url: None,
            })
        })
        .collect();
    Ok(files)
}

fn google_download(
    token: &str,
    id: &str,
    known_mime: Option<&str>,
    known_name: Option<&str>,
    resource_key: Option<&str>,
) -> Result<(String, Vec<u8>), String> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) {
        return Err("The Google Drive file ID is not valid.".into());
    }
    let (mime, name) = if let (Some(mime), Some(name)) = (known_mime, known_name) {
        (mime.to_string(), name.to_string())
    } else {
        let mut url = format!("https://www.googleapis.com/drive/v3/files/{}?fields=id,name,mimeType&supportsAllDrives=true", query_escape(id));
        if let Some(key) = resource_key {
            url.push_str("&resourceKey=");
            url.push_str(&query_escape(key));
        }
        let headers = resource_key.map(|key| vec![("X-Goog-Drive-Resource-Keys".into(), format!("{id}/{key}"))]).unwrap_or_default();
        let value = get_json(&url, token, &headers)?;
        (
            value.get("mimeType").and_then(Value::as_str).unwrap_or("").to_string(),
            value.get("name").and_then(Value::as_str).unwrap_or("GoogleDrive").to_string(),
        )
    };
    let url = if mime == GOOGLE_DOC {
        format!("https://www.googleapis.com/drive/v3/files/{}/export?mimeType={}", query_escape(id), query_escape(GOOGLE_DOCX))
    } else {
        format!("https://www.googleapis.com/drive/v3/files/{}?alt=media&supportsAllDrives=true", query_escape(id))
    };
    let mut headers = vec![("Authorization".into(), format!("Bearer {token}"))];
    if let Some(key) = resource_key {
        headers.push(("X-Goog-Drive-Resource-Keys".into(), format!("{id}/{key}")));
    }
    let bytes = get_bytes(&url, MAX_DOCUMENT_BYTES, &headers)?;
    if looks_like_html(&bytes) {
        return Err("Google Drive returned a sign-in page instead of a document.".into());
    }
    let name = infer_document_name(Some(&name), &bytes, "GoogleDrive")?;
    Ok((name, bytes))
}

fn google_metadata(token: &str, id: &str, resource_key: Option<&str>) -> Result<Value, String> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) {
        return Err("The Google Drive file ID is not valid.".into());
    }
    let mut url =
        format!("https://www.googleapis.com/drive/v3/files/{}?fields=id,name,mimeType,parents,version&supportsAllDrives=true", query_escape(id));
    if let Some(key) = resource_key {
        url.push_str("&resourceKey=");
        url.push_str(&query_escape(key));
    }
    let headers = resource_key.map(|key| vec![("X-Goog-Drive-Resource-Keys".into(), format!("{id}/{key}"))]).unwrap_or_default();
    get_json(&url, token, &headers)
}

fn google_file_from_metadata(metadata: &Value, target: &CloudFile) -> Result<CloudFile, String> {
    let id = metadata.get("id").and_then(Value::as_str).unwrap_or(&target.id);
    let remote_name = metadata.get("name").and_then(Value::as_str).unwrap_or(&target.remote_name);
    let mime_type = metadata.get("mimeType").and_then(Value::as_str).map(str::to_string);
    let mut name = remote_name.to_string();
    if mime_type.as_deref() == Some(GOOGLE_DOC) && !name.to_ascii_lowercase().ends_with(".docx") {
        name.push_str(".docx");
    }
    Ok(CloudFile {
        provider: CloudProvider::GoogleDrive,
        id: id.to_string(),
        name,
        remote_name: remote_name.to_string(),
        mime_type,
        parent_id: metadata.get("parents").and_then(Value::as_array).and_then(|p| p.first()).and_then(Value::as_str).map(str::to_string),
        drive_id: None,
        e_tag: None,
        version: metadata.get("version").and_then(Value::as_str).map(str::to_string),
        resource_key: target.resource_key.clone(),
        share_url: None,
    })
}

fn google_upload(token: &str, target: &CloudFile, name: &str, bytes: &[u8]) -> Result<CloudFile, String> {
    if bytes.is_empty() || bytes.len() as u64 > MAX_DOCUMENT_BYTES {
        return Err("The cloud document is empty or exceeds 128 MiB.".into());
    }
    let metadata = google_metadata(token, &target.id, target.resource_key.as_deref())?;
    let current = google_file_from_metadata(&metadata, target)?;
    if let (Some(expected), Some(actual)) = (&target.version, &current.version)
        && expected != actual
    {
        return Err("This Google Drive file changed after it was opened. Reopen it before saving to avoid overwriting newer edits.".into());
    }
    let source_ext = std::path::Path::new(&current.remote_name).extension().and_then(|ext| ext.to_str()).unwrap_or("").to_ascii_lowercase();
    let is_legacy_doc = source_ext == "doc";
    // Drive converts a Word upload back to a Google Doc on update, replacing the document's
    // content while keeping its Drive ID, title, sharing and folder. Legacy binary `.doc` files
    // cannot be imported in place, so save those as a sibling `.docx` instead.
    if current.mime_type.as_deref() == Some(GOOGLE_DOC) {
        return google_update_native_doc(token, &current, bytes);
    }
    if is_legacy_doc {
        return google_create_docx(token, &current, name, bytes);
    }
    if current.mime_type.as_deref() != Some(GOOGLE_DOCX) && source_ext != "docx" {
        return Err("Direct cloud saving supports Google Docs and .docx files. Use Save As for this format.".into());
    }
    let url = format!(
        "https://www.googleapis.com/upload/drive/v3/files/{}?uploadType=media&supportsAllDrives=true&fields=id,name,mimeType,parents,version",
        query_escape(&current.id)
    );
    let mut req = FetchRequest::get(url, MAX_API_BYTES);
    req.method = HttpMethod::Patch;
    req.body = Some((GOOGLE_DOCX.into(), bytes.to_vec()));
    req.headers.push(("Authorization".into(), format!("Bearer {token}")));
    let saved = post_json(req)?;
    google_file_from_metadata(&saved, &current)
}

fn google_update_native_doc(token: &str, target: &CloudFile, bytes: &[u8]) -> Result<CloudFile, String> {
    let req = google_native_doc_update_request(token, target, bytes)?;
    let saved = post_json(req)?;
    let saved = google_file_from_metadata(&saved, target)?;
    if saved.mime_type.as_deref() != Some(GOOGLE_DOC) {
        return Err("Google Drive didn't keep this file in Google Docs format after saving.".into());
    }
    Ok(saved)
}

fn google_native_doc_update_request(token: &str, target: &CloudFile, bytes: &[u8]) -> Result<FetchRequest, String> {
    let boundary = format!("doc4me-{}", random_url_token(18)?);
    let metadata = serde_json::json!({"mimeType": GOOGLE_DOC});
    let body = google_multipart_body(&boundary, &metadata, GOOGLE_DOCX, bytes);
    let url = format!(
        "https://www.googleapis.com/upload/drive/v3/files/{}?uploadType=multipart&supportsAllDrives=true&fields=id,name,mimeType,parents,version",
        query_escape(&target.id)
    );
    let mut req = FetchRequest::get(url, MAX_API_BYTES);
    req.method = HttpMethod::Patch;
    req.body = Some((format!("multipart/related; boundary={boundary}"), body));
    req.headers.push(("Authorization".into(), format!("Bearer {token}")));
    Ok(req)
}

fn google_create_docx(token: &str, source: &CloudFile, name: &str, bytes: &[u8]) -> Result<CloudFile, String> {
    let created = post_json(google_create_docx_request(token, source, name, bytes)?)?;
    google_file_from_metadata(&created, source)
}

fn google_create_docx_request(token: &str, source: &CloudFile, name: &str, bytes: &[u8]) -> Result<FetchRequest, String> {
    let name = safe_docx_name(name)?;
    let boundary = format!("doc4me-{}", random_url_token(18)?);
    let metadata = serde_json::json!({"name": name, "mimeType": GOOGLE_DOCX, "parents": source.parent_id.iter().collect::<Vec<_>>()});
    let body = google_multipart_body(&boundary, &metadata, GOOGLE_DOCX, bytes);
    let url = "https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart&supportsAllDrives=true&fields=id,name,mimeType,parents,version";
    let mut req = FetchRequest::get(url, MAX_API_BYTES);
    req.method = HttpMethod::Post;
    req.body = Some((format!("multipart/related; boundary={boundary}"), body));
    req.headers.push(("Authorization".into(), format!("Bearer {token}")));
    Ok(req)
}

fn google_multipart_body(boundary: &str, metadata: &Value, media_type: &str, bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 1024);
    body.extend_from_slice(format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{}\r\n", metadata).as_bytes());
    body.extend_from_slice(format!("--{boundary}\r\nContent-Type: {media_type}\r\n\r\n").as_bytes());
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--").as_bytes());
    body
}

fn safe_docx_name(name: &str) -> Result<String, String> {
    let leaf = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    let stem = std::path::Path::new(leaf).file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()).ok_or("The cloud file name is invalid.")?;
    let name = format!("{stem}.docx");
    if name.chars().any(char::is_control) || name.len() > 240 || matches!(name.as_str(), ".docx" | "..docx") {
        return Err("The cloud file name is invalid.".into());
    }
    Ok(name)
}

fn post_json(mut request: FetchRequest) -> Result<Value, String> {
    request.capture_http_errors = true;
    let bytes = crate::fetch::fetch(&request)?;
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|e| format!("cloud service returned unreadable data: {e}"))?;
    if let Some(message) = value
        .pointer("/error/message")
        .and_then(Value::as_str)
        .or_else(|| value.get("error_description").and_then(Value::as_str))
        .or_else(|| value.get("error").and_then(Value::as_str))
    {
        return Err(format!("cloud service request failed: {}", message.chars().take(240).collect::<String>()));
    }
    Ok(value)
}

fn onedrive_files(token: &str) -> Result<Vec<CloudFile>, String> {
    let url = "https://graph.microsoft.com/v1.0/me/drive/root/children?$top=100&$select=id,name,file,parentReference,eTag";
    let value = get_json(url, token, &[])?;
    let files = value
        .get("value")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let id = file.get("id")?.as_str()?.to_string();
            let mime = file.get("file").and_then(|f| f.get("mimeType")).and_then(Value::as_str).map(str::to_string);
            let name = file.get("name")?.as_str()?.to_string();
            (file.get("file").is_some() && supported_name(&name)).then_some(CloudFile {
                provider: CloudProvider::OneDrive,
                id,
                name: name.clone(),
                remote_name: name,
                mime_type: mime,
                parent_id: file.pointer("/parentReference/id").and_then(Value::as_str).map(str::to_string),
                drive_id: file.pointer("/parentReference/driveId").and_then(Value::as_str).map(str::to_string),
                e_tag: file.get("eTag").and_then(Value::as_str).map(str::to_string),
                version: None,
                resource_key: None,
                share_url: None,
            })
        })
        .collect();
    Ok(files)
}

fn onedrive_download_item(token: &str, file: &CloudFile) -> Result<(String, Vec<u8>, CloudFile), String> {
    if file.id.is_empty() || file.id.len() > 1024 || file.id.chars().any(char::is_control) {
        return Err("The OneDrive file ID is not valid.".into());
    }
    let endpoint = format!("https://graph.microsoft.com/v1.0/me/drive/items/{}", path_escape(&file.id));
    let fields = "id,name,file,parentReference,eTag,@microsoft.graph.downloadUrl";
    let url = microsoft_download_select_url(&endpoint, "$select", fields)?;
    let mut metadata = get_json(&url, token, &[])?;
    ensure_microsoft_download_url(token, &endpoint, &mut metadata, &[])?;
    if metadata.get("file").is_none() {
        return Err("That OneDrive item isn't a document.".into());
    }
    let name = metadata.get("name").and_then(Value::as_str).unwrap_or(&file.remote_name);
    let content_url = onedrive_item_content_url(&metadata, file)?;
    let bytes = microsoft_download(&metadata, token, &content_url, false)?;
    let name = infer_document_name(Some(name), &bytes, "OneDrive")?;
    let target = CloudFile {
        provider: CloudProvider::OneDrive,
        id: metadata.get("id").and_then(Value::as_str).unwrap_or(&file.id).to_string(),
        name: name.clone(),
        remote_name: metadata.get("name").and_then(Value::as_str).unwrap_or(&file.remote_name).to_string(),
        mime_type: metadata.pointer("/file/mimeType").and_then(Value::as_str).map(str::to_string),
        parent_id: metadata.pointer("/parentReference/id").and_then(Value::as_str).map(str::to_string),
        drive_id: metadata.pointer("/parentReference/driveId").and_then(Value::as_str).map(str::to_string),
        e_tag: metadata.get("eTag").and_then(Value::as_str).map(str::to_string),
        version: None,
        resource_key: None,
        share_url: None,
    };
    Ok((name, bytes, target))
}

fn onedrive_download_share(token: &str, link: &str) -> Result<(String, Vec<u8>, CloudFile), String> {
    let metadata = onedrive_share_metadata(token, link, true)?;
    if metadata.get("file").is_none() {
        return Err("That OneDrive link points to a folder, not a document.".into());
    }
    let name = metadata.get("name").and_then(Value::as_str).unwrap_or("OneDrive");
    let content_url = onedrive_share_content_url(link);
    let bytes = microsoft_download(&metadata, token, &content_url, true)?;
    let name = infer_document_name(Some(name), &bytes, "OneDrive")?;
    let target = CloudFile {
        provider: CloudProvider::OneDrive,
        id: metadata.get("id").and_then(Value::as_str).unwrap_or_default().to_string(),
        name: name.clone(),
        remote_name: metadata.get("name").and_then(Value::as_str).unwrap_or(&name).to_string(),
        mime_type: metadata.pointer("/file/mimeType").and_then(Value::as_str).map(str::to_string),
        parent_id: metadata.pointer("/parentReference/id").and_then(Value::as_str).map(str::to_string),
        drive_id: metadata.pointer("/parentReference/driveId").and_then(Value::as_str).map(str::to_string),
        e_tag: metadata.get("eTag").and_then(Value::as_str).map(str::to_string),
        version: None,
        resource_key: None,
        share_url: Some(link.to_string()),
    };
    Ok((name, bytes, target))
}

fn onedrive_share_metadata(token: &str, link: &str, include_download: bool) -> Result<Value, String> {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let share_id = format!("u!{}", URL_SAFE_NO_PAD.encode(link.as_bytes()));
    let encoded = path_escape(&share_id);
    let endpoint = format!("https://graph.microsoft.com/v1.0/shares/{encoded}/driveItem");
    let select = if include_download { "id,name,file,parentReference,eTag,@microsoft.graph.downloadUrl" } else { "id,name,file,parentReference,eTag" };
    let url = microsoft_download_select_url(&endpoint, "$select", select)?;
    let extra = [("Prefer".into(), "redeemSharingLink".into())];
    let mut metadata = get_json(&url, token, &extra)?;
    if include_download {
        ensure_microsoft_download_url(token, &endpoint, &mut metadata, &extra)?;
    }
    Ok(metadata)
}

fn onedrive_file_from_metadata(metadata: &Value, fallback: &CloudFile) -> Result<CloudFile, String> {
    let name = metadata.get("name").and_then(Value::as_str).unwrap_or(&fallback.remote_name).to_string();
    let parser_name = infer_document_name(Some(&name), b"", "OneDrive").unwrap_or_else(|_| name.clone());
    let id = metadata.get("id").and_then(Value::as_str).unwrap_or(&fallback.id).to_string();
    Ok(CloudFile {
        provider: CloudProvider::OneDrive,
        id,
        name: parser_name,
        remote_name: name,
        mime_type: metadata.pointer("/file/mimeType").and_then(Value::as_str).map(str::to_string),
        parent_id: metadata.pointer("/parentReference/id").and_then(Value::as_str).map(str::to_string),
        drive_id: metadata.pointer("/parentReference/driveId").and_then(Value::as_str).map(str::to_string),
        e_tag: metadata.get("eTag").and_then(Value::as_str).map(str::to_string),
        version: None,
        resource_key: None,
        share_url: fallback.share_url.clone(),
    })
}

fn onedrive_upload(token: &str, target: &CloudFile, name: &str, bytes: &[u8]) -> Result<CloudFile, String> {
    if bytes.is_empty() || bytes.len() as u64 > MAX_DOCUMENT_BYTES {
        return Err("The cloud document is empty or exceeds 128 MiB.".into());
    }
    let metadata = if let Some(link) = &target.share_url {
        onedrive_share_metadata(token, link, false)?
    } else {
        let item_url =
            target.drive_id.as_deref().map(|drive| format!("/drives/{}/items", path_escape(drive))).unwrap_or_else(|| "/me/drive/items".into());
        let url = format!("https://graph.microsoft.com/v1.0{item_url}/{}?$select=id,name,file,parentReference,eTag", path_escape(&target.id));
        get_json(&url, token, &[])?
    };
    if metadata.get("file").is_none() {
        return Err("That OneDrive item isn't a document.".into());
    }
    let current = onedrive_file_from_metadata(&metadata, target)?;
    if let (Some(expected), Some(actual)) = (&target.e_tag, &current.e_tag)
        && expected != actual
        && std::path::Path::new(&current.remote_name).extension().and_then(|e| e.to_str()).is_none_or(|e| !e.eq_ignore_ascii_case("doc"))
    {
        return Err("This OneDrive file changed after it was opened. Reopen it before saving to avoid overwriting newer edits.".into());
    }
    let req = onedrive_upload_request(token, &current, name, bytes)?;
    let saved = post_json(req)?;
    onedrive_file_from_metadata(&saved, &current)
}

fn onedrive_upload_request(token: &str, current: &CloudFile, name: &str, bytes: &[u8]) -> Result<FetchRequest, String> {
    let legacy_doc = std::path::Path::new(&current.remote_name).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("doc"));
    let url = if legacy_doc {
        let parent = current.parent_id.as_deref().ok_or("OneDrive didn't return the source folder for this .doc file.")?;
        let name = safe_docx_name(name)?;
        let parent_url =
            current.drive_id.as_deref().map(|drive| format!("/drives/{}/items", path_escape(drive))).unwrap_or_else(|| "/me/drive/items".into());
        format!(
            "https://graph.microsoft.com/v1.0{parent_url}/{}:/{}:/content?@microsoft.graph.conflictBehavior=rename",
            path_escape(parent),
            path_escape(&name)
        )
    } else {
        if !current.remote_name.to_ascii_lowercase().ends_with(".docx") {
            return Err("Direct OneDrive saving supports .docx files. Use Save As for this format.".into());
        }
        let item_url =
            current.drive_id.as_deref().map(|drive| format!("/drives/{}/items", path_escape(drive))).unwrap_or_else(|| "/me/drive/items".into());
        format!("https://graph.microsoft.com/v1.0{item_url}/{}/content", path_escape(&current.id))
    };
    let mut req = FetchRequest::get(url, MAX_API_BYTES);
    req.method = HttpMethod::Put;
    req.body = Some((GOOGLE_DOCX.into(), bytes.to_vec()));
    req.headers.push(("Authorization".into(), format!("Bearer {token}")));
    Ok(req)
}

fn microsoft_download_select_url(endpoint: &str, parameter: &str, fields: &str) -> Result<String, String> {
    let mut url = Url::parse(endpoint).map_err(|_| "Microsoft Graph returned an invalid item URL.")?;
    url.query_pairs_mut().append_pair(parameter, fields);
    Ok(url.to_string())
}

fn ensure_microsoft_download_url(
    token: &str,
    endpoint: &str,
    item: &mut Value,
    extra: &[(String, String)],
) -> Result<(), String> {
    if item.get("@microsoft.graph.downloadUrl").and_then(Value::as_str).is_some_and(|url| !url.is_empty()) {
        return Ok(());
    }
    // Microsoft Learn's JavaScript example uses `select=` for this annotation. Retry with both
    // supported query spellings and only the fields needed for the short-lived download URL.
    for parameter in ["select", "$select"] {
        let url = microsoft_download_select_url(endpoint, parameter, "id,@microsoft.graph.downloadUrl")?;
        if let Ok(value) = get_json(&url, token, extra)
            && let Some(download_url) = value
                .get("@microsoft.graph.downloadUrl")
                .and_then(Value::as_str)
                .filter(|url| !url.is_empty())
        {
            if let Some(object) = item.as_object_mut() {
                object.insert("@microsoft.graph.downloadUrl".into(), Value::String(download_url.to_string()));
            }
            return Ok(());
        }
    }
    Ok(())
}

fn onedrive_item_content_url(item: &Value, fallback: &CloudFile) -> Result<String, String> {
    let id = item.get("id").and_then(Value::as_str).unwrap_or(&fallback.id);
    if id.is_empty() || id.len() > 1024 || id.chars().any(char::is_control) {
        return Err("The OneDrive file ID is not valid.".into());
    }
    let drive_id = item.pointer("/parentReference/driveId").and_then(Value::as_str).or(fallback.drive_id.as_deref());
    let collection = drive_id
        .map(|drive| format!("/drives/{}/items", path_escape(drive)))
        .unwrap_or_else(|| "/me/drive/items".into());
    Ok(format!(
        "https://graph.microsoft.com/v1.0{collection}/{}/content",
        path_escape(id)
    ))
}

fn onedrive_share_content_url(link: &str) -> String {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let share_id = format!("u!{}", URL_SAFE_NO_PAD.encode(link.as_bytes()));
    format!("https://graph.microsoft.com/v1.0/shares/{}/driveItem/content", path_escape(&share_id))
}

/// Prefer a known Microsoft preauthenticated download URL. If it is absent, untrusted, or fails,
/// the desktop HTTP client can follow Graph's `/content` redirect without forwarding the token.
fn microsoft_download(
    item: &Value,
    token: &str,
    content_url: &str,
    redeem_sharing_link: bool,
) -> Result<Vec<u8>, String> {
    if let Some(parsed) = item
        .get("@microsoft.graph.downloadUrl")
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty())
        .and_then(|url| Url::parse(url).ok())
    {
        let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
        let trusted_host = host.ends_with(".sharepoint.com")
            || host.ends_with(".sharepoint-df.com")
            || host.ends_with(".sharepointonline.com")
            || host.ends_with(".1drv.com")
            || host.ends_with(".1drv.ms")
            || host == "onedrive.live.com"
            || host == "api.onedrive.com";
        if parsed.scheme() == "https"
            && trusted_host
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && parsed.port().is_none()
            && let Ok(bytes) = get_bytes(parsed.as_str(), MAX_DOCUMENT_BYTES, &[])
        {
            return Ok(bytes);
        }
    }

    // Some OneDrive accounts use download hosts outside the known list, or Graph omits the URL.
    // Ask Graph for a fresh /content redirect; the desktop fetcher strips Authorization before
    // following it to the file host.
    let mut headers = vec![("Authorization".into(), format!("Bearer {token}"))];
    if redeem_sharing_link {
        headers.push(("Prefer".into(), "redeemSharingLink".into()));
    }
    get_bytes(content_url, MAX_DOCUMENT_BYTES, &headers)
}

fn onedrive_public_download(url: &Url) -> Result<Vec<u8>, String> {
    let mut direct = url.clone();
    direct.query_pairs_mut().append_pair("download", "1");
    let req = FetchRequest::get(direct.as_str(), MAX_DOCUMENT_BYTES);
    let bytes = crate::fetch::fetch(&req)?;
    if looks_like_html(&bytes) {
        return Err("The OneDrive link returned a sign-in page.".into());
    }
    Ok(bytes)
}

fn get_json(url: &str, token: &str, extra: &[(String, String)]) -> Result<Value, String> {
    let mut headers = vec![("Authorization".into(), format!("Bearer {token}")), ("Accept".into(), "application/json".into())];
    headers.extend_from_slice(extra);
    let mut request = FetchRequest::get(url, MAX_API_BYTES);
    request.headers = headers;
    request.capture_http_errors = true;
    let bytes = crate::fetch::fetch(&request)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|e| format!("cloud service returned unreadable data: {e}"))?;
    if let Some(message) = value.pointer("/error/message").and_then(Value::as_str) {
        return Err(format!("cloud service request failed: {}", message.chars().take(240).collect::<String>()));
    }
    Ok(value)
}

fn get_bytes(url: &str, max_bytes: u64, headers: &[(String, String)]) -> Result<Vec<u8>, String> {
    let mut request = FetchRequest::get(url, max_bytes);
    request.headers.extend_from_slice(headers);
    crate::fetch::fetch(&request)
}

fn supported_name(name: &str) -> bool {
    let extension = std::path::Path::new(name).extension().and_then(|ext| ext.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(
        extension.as_str(),
        "docx" | "docm" | "dotx" | "dotm" | "doc" | "dot" | "odt" | "rtf" | "txt" | "md" | "html" | "htm" | "tex" | "json" | "xml"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_google_doc_save_updates_the_existing_doc_with_docx_conversion() {
        let target = CloudFile {
            provider: CloudProvider::GoogleDrive,
            id: "document-id".into(),
            name: "Plan.docx".into(),
            remote_name: "Plan".into(),
            mime_type: Some(GOOGLE_DOC.into()),
            parent_id: Some("folder-id".into()),
            drive_id: None,
            e_tag: None,
            version: Some("7".into()),
            resource_key: None,
            share_url: None,
        };
        let request = google_native_doc_update_request("test-token", &target, b"docx-bytes").unwrap();
        assert_eq!(request.method, HttpMethod::Patch);
        assert!(request.url.contains("/files/document-id?uploadType=multipart"));
        assert!(request.url.contains("supportsAllDrives=true"));
        let (content_type, body) = request.body.unwrap();
        assert!(content_type.starts_with("multipart/related; boundary=doc4me-"));
        let boundary = content_type.split("boundary=").nth(1).unwrap();
        let body = String::from_utf8(body).unwrap();
        assert!(body.contains(&format!("\"mimeType\":\"{GOOGLE_DOC}\"")));
        assert!(body.contains(&format!("Content-Type: {GOOGLE_DOCX}")));
        assert!(body.contains("docx-bytes"));
        assert!(body.ends_with(&format!("--{boundary}--")));
    }

    #[test]
    fn legacy_google_doc_save_creates_a_docx_in_the_same_folder() {
        let source = CloudFile {
            provider: CloudProvider::GoogleDrive,
            id: "legacy-id".into(),
            name: "Report.doc".into(),
            remote_name: "Report.doc".into(),
            mime_type: Some("application/msword".into()),
            parent_id: Some("folder-id".into()),
            drive_id: None,
            e_tag: None,
            version: Some("4".into()),
            resource_key: None,
            share_url: None,
        };
        let request = google_create_docx_request("test-token", &source, "Report.docx", b"docx-bytes").unwrap();
        assert_eq!(request.method, HttpMethod::Post);
        assert!(request.url.contains("/files?uploadType=multipart"));
        assert!(request.url.contains("supportsAllDrives=true"));
        let (content_type, body) = request.body.unwrap();
        assert!(content_type.starts_with("multipart/related; boundary=doc4me-"));
        let boundary = content_type.split("boundary=").nth(1).unwrap();
        let body = String::from_utf8(body).unwrap();
        assert!(body.contains("\"name\":\"Report.docx\""));
        assert!(body.contains(&format!("\"mimeType\":\"{GOOGLE_DOCX}\"")));
        assert!(body.contains("\"parents\":[\"folder-id\"]"));
        assert!(body.contains("docx-bytes"));
        assert!(body.ends_with(&format!("--{boundary}--")));
    }

    #[test]
    fn onedrive_docx_saves_in_place_and_legacy_doc_saves_as_a_sibling() {
        let docx = CloudFile {
            provider: CloudProvider::OneDrive,
            id: "docx-id".into(),
            name: "Report.docx".into(),
            remote_name: "Report.docx".into(),
            mime_type: Some(GOOGLE_DOCX.into()),
            parent_id: Some("folder-id".into()),
            drive_id: Some("drive-id".into()),
            e_tag: Some("etag-1".into()),
            version: None,
            resource_key: None,
            share_url: None,
        };
        let request = onedrive_upload_request("test-token", &docx, "Report.docx", b"docx-bytes").unwrap();
        assert_eq!(request.method, HttpMethod::Put);
        assert!(request.url.ends_with("/drives/drive-id/items/docx-id/content"));
        assert!(!request.headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("If-Match")));
        assert_eq!(request.body, Some((GOOGLE_DOCX.into(), b"docx-bytes".to_vec())));

        let legacy_doc = CloudFile {
            id: "doc-id".into(),
            name: "Old Report.doc".into(),
            remote_name: "Old Report.doc".into(),
            e_tag: Some("etag-2".into()),
            ..docx
        };
        let request = onedrive_upload_request("test-token", &legacy_doc, "Old Report.docx", b"docx-bytes").unwrap();
        assert_eq!(request.method, HttpMethod::Put);
        assert!(request.url.contains("/drives/drive-id/items/folder-id:/Old%20Report.docx:/content?@microsoft.graph.conflictBehavior=rename"));
        assert!(!request.headers.iter().any(|(name, _)| name == "If-Match"));
        assert_eq!(request.body, Some((GOOGLE_DOCX.into(), b"docx-bytes".to_vec())));
    }
}

fn name_hint(url: &Url) -> Option<&str> {
    url.path_segments()?.next_back().filter(|name| supported_name(name))
}

fn infer_document_name(hint: Option<&str>, bytes: &[u8], fallback: &str) -> Result<String, String> {
    if looks_like_html(bytes) {
        return Err("The cloud link returned a web page instead of a document.".into());
    }
    let mut name = hint.map(|name| name.rsplit(['/', '\\']).next().unwrap_or(name).to_string()).unwrap_or_default();
    if name.is_empty() {
        name = fallback.to_string();
    }
    if !supported_name(&name) {
        if std::path::Path::new(&name).extension().is_some() {
            return Err("That cloud file format isn't supported by Doc4Me.".into());
        }
        let extension = if bytes.starts_with(b"PK\x03\x04") {
            "docx"
        } else if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
            "doc"
        } else if bytes.starts_with(b"{\\rtf") {
            "rtf"
        } else if std::str::from_utf8(bytes).is_ok() {
            "txt"
        } else {
            return Err("Doc4Me couldn't identify a supported document in this cloud file.".into());
        };
        name.push('.');
        name.push_str(extension);
    }
    if name.chars().any(char::is_control) || name.len() > 240 {
        return Err("The cloud file has an invalid name.".into());
    }
    Ok(name)
}

fn looks_like_html(bytes: &[u8]) -> bool {
    let start = bytes.iter().take(256).copied().skip_while(u8::is_ascii_whitespace).take(24).collect::<Vec<_>>();
    let start = String::from_utf8_lossy(&start).to_ascii_lowercase();
    start.starts_with("<html") || start.starts_with("<!doctype") || start.starts_with("<head")
}

fn query_escape(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes()).collect()
}

fn path_escape(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}
