//! Browser access to Google Drive and OneDrive. Authentication and API requests stay in the
//! browser, so the same flow works on the static GitHub Pages build without a server secret.

use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::mpsc};

use base64::Engine as _;
use doc4me_ui_egui::cloud_drive::{
    CloudDriveAction, CloudDriveAnswer, CloudDriveHook, CloudDriveRequest, CloudDriveResponse, CloudFile, CloudProvider, google_drive_scope,
};
use js_sys::{Function, Object, Promise, Reflect, Uint8Array};
use serde_json::{Value, json};
use sha2::Digest as _;
use url::Url;
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;

const MAX_DOCUMENT_BYTES: u64 = 128 * 1024 * 1024;
const MAX_API_BYTES: u64 = 2 * 1024 * 1024;
const GOOGLE_DOC: &str = "application/vnd.google-apps.document";
const GOOGLE_DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const CALLBACK_FILE: &str = "oauth-callback.html";
const MICROSOFT_AUTHORIZE_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
const MICROSOFT_TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";

#[derive(Clone)]
struct OAuthToken {
    access_token: String,
    client_id: String,
    expires_at: f64,
    write_access: bool,
}

#[derive(Default)]
struct Manager {
    tokens: HashMap<CloudProvider, OAuthToken>,
}

enum PendingAuth {
    Google(GoogleAuth),
    Microsoft(MicrosoftAuth),
}

struct GoogleAuth {
    promise: Promise,
    // The GIS callback must remain alive until its promise settles.
    _callback: Closure<dyn FnMut(JsValue)>,
    client_id: String,
    write_access: bool,
}

struct MicrosoftAuth {
    popup: web_sys::Window,
    client_id: String,
    redirect_uri: String,
    verifier: String,
    state: String,
    scope: String,
    write_access: bool,
    origin: String,
}

struct OAuthReply {
    code: String,
}

pub fn hook(ctx: &egui::Context) -> CloudDriveHook {
    let manager = Rc::new(RefCell::new(Manager::default()));
    let ctx = ctx.clone();
    Box::new(move |request| {
        let (tx, rx) = mpsc::channel();
        // Open OAuth popups in this synchronous user-gesture callback. Waiting until the async
        // task runs would lose the browser's permission to open one.
        let auth = prepare_auth(&manager, &request);
        let tokens = manager.clone();
        let repaint = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let result = match auth {
                Ok(auth) => run(&tokens, request, auth).await,
                Err(error) => Err(error),
            };
            let _ = tx.send(result);
            repaint.request_repaint();
        });
        rx
    })
}

fn prepare_auth(manager: &Rc<RefCell<Manager>>, request: &CloudDriveRequest) -> Result<Option<PendingAuth>, String> {
    let (provider, write_access) = match &request.action {
        CloudDriveAction::List(provider) => (*provider, false),
        CloudDriveAction::Download(file) => (file.provider, false),
        CloudDriveAction::OpenLink(link) => (provider_for_url(&parse_cloud_url(link)?)?, false),
        CloudDriveAction::Save { file, .. } => (file.provider, true),
    };
    let client_id = validate_client_id(provider, client_id(provider, request))?;
    let needs_auth = manager.borrow().tokens.get(&provider).is_none_or(|token| {
        token.client_id != client_id || token.expires_at <= js_sys::Date::now() + 30_000.0 || (write_access && !token.write_access)
    });
    if !needs_auth {
        return Ok(None);
    }
    match provider {
        CloudProvider::GoogleDrive => begin_google_auth(&client_id, write_access).map(PendingAuth::Google).map(Some),
        CloudProvider::OneDrive => begin_microsoft_auth(&client_id, write_access).map(PendingAuth::Microsoft).map(Some),
    }
}

async fn run(manager: &Rc<RefCell<Manager>>, request: CloudDriveRequest, auth: Option<PendingAuth>) -> CloudDriveAnswer {
    match request.action {
        CloudDriveAction::List(provider) => {
            let token =
                access_token(manager, provider, request_client_id(provider, &request.google_client_id, &request.onedrive_client_id), false, auth)
                    .await?;
            let files = match provider {
                CloudProvider::GoogleDrive => google_files(&token).await?,
                CloudProvider::OneDrive => onedrive_files(&token).await?,
            };
            Ok(CloudDriveResponse::Files { provider, files })
        }
        CloudDriveAction::Download(file) => {
            let token = access_token(
                manager,
                file.provider,
                request_client_id(file.provider, &request.google_client_id, &request.onedrive_client_id),
                false,
                auth,
            )
            .await?;
            let (name, bytes, target) = match file.provider {
                CloudProvider::GoogleDrive => {
                    let metadata = google_metadata(&token, &file.id, file.resource_key.as_deref()).await?;
                    let (name, bytes) = google_download(&token, &metadata, file.resource_key.as_deref()).await?;
                    let target = google_file_from_metadata(&metadata, &file);
                    (name, bytes, target)
                }
                CloudProvider::OneDrive => onedrive_download_item(&token, &file).await?,
            };
            Ok(CloudDriveResponse::Document { name, bytes, target: Some(target) })
        }
        CloudDriveAction::OpenLink(link) => {
            let url = parse_cloud_url(&link)?;
            let provider = provider_for_url(&url)?;
            let token =
                access_token(manager, provider, request_client_id(provider, &request.google_client_id, &request.onedrive_client_id), false, auth)
                    .await?;
            match provider {
                CloudProvider::GoogleDrive => {
                    let (id, resource_key) = google_id(&url)?;
                    let metadata = google_metadata(&token, &id, resource_key.as_deref()).await?;
                    let (name, bytes) = google_download(&token, &metadata, resource_key.as_deref()).await?;
                    let target = google_link_target(&id, &metadata, resource_key.as_deref());
                    Ok(CloudDriveResponse::Document { name, bytes, target: Some(target) })
                }
                CloudProvider::OneDrive => {
                    let (name, bytes, target) = onedrive_download_share(&token, url.as_str()).await?;
                    Ok(CloudDriveResponse::Document { name, bytes, target: Some(target) })
                }
            }
        }
        CloudDriveAction::Save { file, name, bytes } => {
            let token = access_token(
                manager,
                file.provider,
                request_client_id(file.provider, &request.google_client_id, &request.onedrive_client_id),
                true,
                auth,
            )
            .await?;
            let target = match file.provider {
                CloudProvider::GoogleDrive => google_upload(&token, &file, &name, &bytes).await?,
                CloudProvider::OneDrive => onedrive_upload(&token, &file, &name, &bytes).await?,
            };
            Ok(CloudDriveResponse::Saved { target })
        }
    }
}

async fn access_token(
    manager: &Rc<RefCell<Manager>>,
    provider: CloudProvider,
    requested_client_id: &str,
    write_access: bool,
    auth: Option<PendingAuth>,
) -> Result<String, String> {
    let client_id = validate_client_id(provider, requested_client_id)?;
    if let Some(token) = manager.borrow().tokens.get(&provider)
        && token.client_id == client_id
        && token.expires_at > js_sys::Date::now() + 30_000.0
        && (!write_access || token.write_access)
    {
        return Ok(token.access_token.clone());
    }
    let token = match auth.ok_or_else(|| "The cloud sign-in window was blocked. Allow pop-ups for this site, then try again.".to_string())? {
        PendingAuth::Google(auth) if provider == CloudProvider::GoogleDrive => finish_google_auth(auth).await?,
        PendingAuth::Microsoft(auth) if provider == CloudProvider::OneDrive => finish_microsoft_auth(auth).await?,
        _ => return Err("The cloud sign-in response did not match the requested provider.".into()),
    };
    let access = token.access_token.clone();
    manager.borrow_mut().tokens.insert(provider, token);
    Ok(access)
}

fn client_id(provider: CloudProvider, request: &CloudDriveRequest) -> &str {
    match provider {
        CloudProvider::GoogleDrive => &request.google_client_id,
        CloudProvider::OneDrive => &request.onedrive_client_id,
    }
}

fn request_client_id<'a>(provider: CloudProvider, google_client_id: &'a str, onedrive_client_id: &'a str) -> &'a str {
    match provider {
        CloudProvider::GoogleDrive => google_client_id,
        CloudProvider::OneDrive => onedrive_client_id,
    }
}

fn validate_client_id(provider: CloudProvider, client_id: &str) -> Result<String, String> {
    let client_id = client_id.trim();
    if client_id.is_empty() {
        let name = match provider {
            CloudProvider::GoogleDrive => "Google Drive",
            CloudProvider::OneDrive => "OneDrive",
        };
        return Err(format!("Enter a {name} web OAuth client ID in File › Options › Trust Center first."));
    }
    if client_id.len() > 1024 || client_id.chars().any(char::is_control) {
        return Err("The OAuth client ID is not valid.".into());
    }
    Ok(client_id.to_string())
}

fn begin_google_auth(client_id: &str, write_access: bool) -> Result<GoogleAuth, String> {
    let window = web_sys::window().ok_or("no browser window")?;
    let google = Reflect::get(window.as_ref(), &JsValue::from_str("google")).map_err(js_error)?;
    let accounts = Reflect::get(&google, &JsValue::from_str("accounts")).map_err(js_error)?;
    let oauth2 = Reflect::get(&accounts, &JsValue::from_str("oauth2")).map_err(js_error)?;
    let init = Reflect::get(&oauth2, &JsValue::from_str("initTokenClient")).map_err(js_error)?.dyn_into::<Function>().map_err(js_error)?;
    let resolver = Rc::new(RefCell::new(None::<Function>));
    let rejecter = Rc::new(RefCell::new(None::<Function>));
    let promise = Promise::new(&mut |resolve, reject| {
        *resolver.borrow_mut() = Some(resolve);
        *rejecter.borrow_mut() = Some(reject);
    });
    let resolve = resolver.clone();
    let reject = rejecter.clone();
    let callback = Closure::<dyn FnMut(JsValue)>::new(move |response| {
        if !Reflect::get(&response, &JsValue::from_str("error")).unwrap_or(JsValue::UNDEFINED).is_undefined() {
            let message = Reflect::get(&response, &JsValue::from_str("error_description"))
                .ok()
                .and_then(|v| v.as_string())
                .or_else(|| Reflect::get(&response, &JsValue::from_str("error")).ok().and_then(|v| v.as_string()))
                .unwrap_or_else(|| "Google sign-in was cancelled.".into());
            if let Some(reject) = reject.borrow().as_ref() {
                let _ = reject.call1(&JsValue::UNDEFINED, &JsValue::from_str(&message));
            }
        } else if let Some(resolve) = resolve.borrow().as_ref() {
            let _ = resolve.call1(&JsValue::UNDEFINED, &response);
        }
    });
    let options = Object::new();
    Reflect::set(&options, &JsValue::from_str("client_id"), &JsValue::from_str(client_id)).map_err(js_error)?;
    Reflect::set(&options, &JsValue::from_str("scope"), &JsValue::from_str(google_drive_scope(write_access))).map_err(js_error)?;
    Reflect::set(&options, &JsValue::from_str("include_granted_scopes"), &JsValue::TRUE).map_err(js_error)?;
    if write_access {
        Reflect::set(&options, &JsValue::from_str("prompt"), &JsValue::from_str("consent")).map_err(js_error)?;
    }
    Reflect::set(&options, &JsValue::from_str("callback"), callback.as_ref()).map_err(js_error)?;
    let client = match init.call1(&oauth2, &options) {
        Ok(client) => client,
        Err(error) => {
            if let Some(reject) = rejecter.borrow().as_ref() {
                let _ = reject.call1(&JsValue::UNDEFINED, &error);
            }
            return Err(js_error(error));
        }
    };
    let request_access =
        Reflect::get(&client, &JsValue::from_str("requestAccessToken")).map_err(js_error)?.dyn_into::<Function>().map_err(js_error)?;
    if let Err(error) = request_access.call0(&client) {
        if let Some(reject) = rejecter.borrow().as_ref() {
            let _ = reject.call1(&JsValue::UNDEFINED, &error);
        }
        return Err(js_error(error));
    }
    Ok(GoogleAuth { promise, _callback: callback, client_id: client_id.to_string(), write_access })
}

async fn finish_google_auth(auth: GoogleAuth) -> Result<OAuthToken, String> {
    let response = JsFuture::from(auth.promise).await.map_err(js_error)?;
    let access_token = string_property(&response, "access_token")?.ok_or("Google did not return an access token")?;
    let seconds = number_property(&response, "expires_in")?.unwrap_or(3600.0).clamp(60.0, 86_400.0);
    let scope = string_property(&response, "scope")?.unwrap_or_default();
    let granted_write = scope.split_ascii_whitespace().any(|scope| scope == "https://www.googleapis.com/auth/drive");
    if auth.write_access && !granted_write {
        return Err("Google did not grant Drive write access. Try signing in again and allow the requested permission.".into());
    }
    Ok(OAuthToken { access_token, client_id: auth.client_id, expires_at: js_sys::Date::now() + seconds * 1000.0, write_access: granted_write })
}

fn begin_microsoft_auth(client_id: &str, write_access: bool) -> Result<MicrosoftAuth, String> {
    let window = web_sys::window().ok_or("no browser window")?;
    let location = window.location();
    let origin = location.origin().map_err(js_error)?;
    let href = location.href().map_err(js_error)?;
    let base = Url::parse(&href).map_err(|_| "The web app URL is invalid.")?;
    let redirect_uri = base.join(CALLBACK_FILE).map_err(|_| "The OAuth callback URL is invalid.")?.to_string();
    let verifier = random_url_token(32)?;
    let state = random_url_token(32)?;
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()));
    let scope = if write_access { "https://graph.microsoft.com/Files.ReadWrite" } else { "https://graph.microsoft.com/Files.Read" };
    let mut auth_url = Url::parse(MICROSOFT_AUTHORIZE_URL).map_err(|_| "The Microsoft sign-in URL is invalid.")?;
    auth_url
        .query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("response_mode", "query")
        .append_pair("scope", scope)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &state)
        .append_pair("prompt", "select_account");
    let popup = window
        .open_with_url_and_target("about:blank", "_blank")
        .map_err(js_error)?
        .ok_or("The cloud sign-in window was blocked. Allow pop-ups for this site, then try again.")?;
    popup.location().set_href(auth_url.as_str()).map_err(js_error)?;
    Ok(MicrosoftAuth { popup, client_id: client_id.to_string(), redirect_uri, verifier, state, scope: scope.to_string(), write_access, origin })
}

async fn finish_microsoft_auth(auth: MicrosoftAuth) -> Result<OAuthToken, String> {
    let reply = wait_for_oauth_reply(&auth.popup, &auth.origin, &auth.state).await?;
    let body = form_body(&[
        ("client_id", &auth.client_id),
        ("code", &reply.code),
        ("code_verifier", &auth.verifier),
        ("grant_type", "authorization_code"),
        ("redirect_uri", &auth.redirect_uri),
        ("scope", &auth.scope),
    ]);
    let response = request(
        "POST",
        MICROSOFT_TOKEN_URL,
        &[("Content-Type".into(), "application/x-www-form-urlencoded".into()), ("Accept".into(), "application/json".into())],
        Some(body.into_bytes()),
        MAX_API_BYTES,
    )
    .await?;
    let value = parse_json(&response, "Microsoft OAuth")?;
    token_from_response(value, auth.client_id, auth.write_access)
}

async fn wait_for_oauth_reply(popup: &web_sys::Window, origin: &str, expected_state: &str) -> Result<OAuthReply, String> {
    let window = web_sys::window().ok_or("no browser window")?;
    let result = Rc::new(RefCell::new(None::<Result<OAuthReply, String>>));
    let received = result.clone();
    let popup_value = JsValue::from(popup.clone());
    let expected_origin = origin.to_string();
    let expected = expected_state.to_string();
    let listener = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |event: web_sys::MessageEvent| {
        if event.origin() != expected_origin || !event.source().is_some_and(|source| Object::is(&JsValue::from(source), &popup_value)) {
            return;
        }
        let data = event.data();
        if string_property(&data, "source").ok().flatten().as_deref() != Some("doc4me-oauth-callback") {
            return;
        }
        if string_property(&data, "state").ok().flatten().as_deref() != Some(expected.as_str()) {
            *received.borrow_mut() = Some(Err("OAuth state validation failed. Try signing in again.".into()));
            return;
        }
        if let Some(error) = string_property(&data, "error").ok().flatten().filter(|error| !error.trim().is_empty()) {
            let detail = string_property(&data, "error_description")
                .ok()
                .flatten()
                .filter(|detail| !detail.trim().is_empty())
                .unwrap_or(error);
            *received.borrow_mut() = Some(Err(format!("Microsoft sign-in failed: {}", detail.chars().take(240).collect::<String>())));
            return;
        }
        match string_property(&data, "code").ok().flatten() {
            Some(code) if !code.is_empty() => *received.borrow_mut() = Some(Ok(OAuthReply { code })),
            _ => *received.borrow_mut() = Some(Err("Microsoft sign-in did not return an authorization code.".into())),
        }
    });
    window.add_event_listener_with_callback("message", listener.as_ref().unchecked_ref()).map_err(js_error)?;
    for _ in 0..600 {
        if let Some(result) = result.borrow_mut().take() {
            let _ = popup.close();
            let _ = window.remove_event_listener_with_callback("message", listener.as_ref().unchecked_ref());
            return result;
        }
        if popup.closed().map_err(js_error)? {
            let _ = window.remove_event_listener_with_callback("message", listener.as_ref().unchecked_ref());
            return Err("The cloud sign-in window was closed before sign-in completed.".into());
        }
        delay(500).await?;
    }
    let _ = popup.close();
    let _ = window.remove_event_listener_with_callback("message", listener.as_ref().unchecked_ref());
    Err("Cloud sign-in timed out. Try connecting again.".into())
}

async fn delay(milliseconds: i32) -> Result<(), String> {
    let window = web_sys::window().ok_or("no browser window")?;
    let promise = Promise::new(&mut |resolve, _| {
        let callback = Closure::once_into_js(move || {
            let _ = resolve.call0(&JsValue::UNDEFINED);
        });
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(callback.unchecked_ref(), milliseconds);
    });
    JsFuture::from(promise).await.map(|_| ()).map_err(js_error)
}

fn token_from_response(value: Value, client_id: String, write_access: bool) -> Result<OAuthToken, String> {
    if let Some(message) = value.get("error_description").and_then(Value::as_str).or_else(|| value.get("error").and_then(Value::as_str)) {
        return Err(format!("OAuth token request failed: {}", message.chars().take(240).collect::<String>()));
    }
    let access_token = value.get("access_token").and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or("OAuth did not return an access token")?;
    let seconds = value.get("expires_in").and_then(Value::as_f64).unwrap_or(3600.0).clamp(60.0, 86_400.0);
    let scope = value.get("scope").and_then(Value::as_str).unwrap_or_default();
    let granted_write = scope.split_ascii_whitespace().any(|scope| scope == "Files.ReadWrite" || scope.ends_with("/Files.ReadWrite"));
    if write_access && !granted_write {
        return Err("Microsoft did not grant OneDrive write access. Try signing in again and allow the requested permission.".into());
    }
    Ok(OAuthToken {
        access_token: access_token.to_string(),
        client_id,
        expires_at: js_sys::Date::now() + seconds * 1000.0,
        write_access: granted_write,
    })
}

fn random_url_token(bytes: usize) -> Result<String, String> {
    let window = web_sys::window().ok_or("no browser window")?;
    let crypto = window.crypto().map_err(js_error)?;
    let mut bytes = vec![0u8; bytes];
    crypto.get_random_values_with_u8_array(&mut bytes).map_err(js_error)?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

async fn google_files(token: &str) -> Result<Vec<CloudFile>, String> {
    let q = "trashed = false and mimeType != 'application/vnd.google-apps.folder'";
    let url = format!(
        "https://www.googleapis.com/drive/v3/files?pageSize=100&orderBy=modifiedTime%20desc&fields=files(id,name,mimeType,parents,version,resourceKey)&q={}",
        query_escape(q)
    );
    let value = get_json(&url, token, &[]).await?;
    Ok(value.get("files").and_then(Value::as_array).into_iter().flatten().filter_map(google_file_from_list).collect())
}

fn google_file_from_list(file: &Value) -> Option<CloudFile> {
    let id = file.get("id")?.as_str()?.to_string();
    let mime = file.get("mimeType").and_then(Value::as_str).map(str::to_string);
    let remote_name = file.get("name")?.as_str()?.to_string();
    let name = if mime.as_deref() == Some(GOOGLE_DOC) && !remote_name.to_ascii_lowercase().ends_with(".docx") {
        format!("{remote_name}.docx")
    } else {
        remote_name.clone()
    };
    (mime.as_deref() == Some(GOOGLE_DOC) || supported_name(&name)).then_some(CloudFile {
        provider: CloudProvider::GoogleDrive,
        id,
        name,
        remote_name,
        mime_type: mime,
        parent_id: file.get("parents").and_then(Value::as_array).and_then(|p| p.first()).and_then(Value::as_str).map(str::to_string),
        drive_id: None,
        e_tag: None,
        version: file.get("version").and_then(google_version),
        resource_key: file.get("resourceKey").and_then(Value::as_str).map(str::to_string),
        share_url: None,
    })
}

fn google_version(file: &Value) -> Option<String> {
    let version = file.get("version")?;
    version.as_str().map(str::to_string).or_else(|| version.as_u64().map(|version| version.to_string()))
}

async fn google_metadata(token: &str, id: &str, resource_key: Option<&str>) -> Result<Value, String> {
    validate_google_id(id)?;
    let mut url = format!(
        "https://www.googleapis.com/drive/v3/files/{}?fields=id,name,mimeType,parents,version,resourceKey&supportsAllDrives=true",
        path_escape(id)
    );
    if let Some(key) = resource_key {
        url.push_str("&resourceKey=");
        url.push_str(&query_escape(key));
    }
    let headers = resource_key.map(|key| vec![("X-Goog-Drive-Resource-Keys".into(), format!("{id}/{key}"))]).unwrap_or_default();
    get_json(&url, token, &headers).await
}

async fn google_download(token: &str, metadata: &Value, resource_key: Option<&str>) -> Result<(String, Vec<u8>), String> {
    let id = metadata.get("id").and_then(Value::as_str).ok_or("Google Drive did not return a file ID")?;
    validate_google_id(id)?;
    let mime = metadata.get("mimeType").and_then(Value::as_str).unwrap_or_default();
    let remote_name = metadata.get("name").and_then(Value::as_str).unwrap_or("GoogleDrive");
    let url = if mime == GOOGLE_DOC {
        format!("https://www.googleapis.com/drive/v3/files/{}/export?mimeType={}", path_escape(id), query_escape(GOOGLE_DOCX))
    } else {
        format!("https://www.googleapis.com/drive/v3/files/{}?alt=media&supportsAllDrives=true", path_escape(id))
    };
    let mut headers = vec![("Authorization".into(), format!("Bearer {token}"))];
    if let Some(key) = resource_key {
        headers.push(("X-Goog-Drive-Resource-Keys".into(), format!("{id}/{key}")));
    }
    let bytes = request("GET", &url, &headers, None, MAX_DOCUMENT_BYTES).await?;
    if looks_like_html(&bytes) {
        return Err("Google Drive returned a sign-in page instead of a document.".into());
    }
    let name =
        if mime == GOOGLE_DOC && !remote_name.to_ascii_lowercase().ends_with(".docx") { format!("{remote_name}.docx") } else { remote_name.into() };
    if !supported_name(&name) {
        return Err("Doc4Me can't open this Google Drive file format.".into());
    }
    Ok((name, bytes))
}

fn google_file_from_metadata(metadata: &Value, fallback: &CloudFile) -> CloudFile {
    let id = metadata.get("id").and_then(Value::as_str).unwrap_or(&fallback.id).to_string();
    let remote_name = metadata.get("name").and_then(Value::as_str).unwrap_or(&fallback.remote_name).to_string();
    let mime_type = metadata.get("mimeType").and_then(Value::as_str).map(str::to_string);
    let name = if mime_type.as_deref() == Some(GOOGLE_DOC) && !remote_name.to_ascii_lowercase().ends_with(".docx") {
        format!("{remote_name}.docx")
    } else {
        remote_name.clone()
    };
    CloudFile {
        provider: CloudProvider::GoogleDrive,
        id,
        name,
        remote_name,
        mime_type,
        parent_id: metadata.get("parents").and_then(Value::as_array).and_then(|p| p.first()).and_then(Value::as_str).map(str::to_string),
        drive_id: None,
        e_tag: None,
        version: metadata.get("version").and_then(google_version),
        resource_key: metadata.get("resourceKey").and_then(Value::as_str).map(str::to_string).or_else(|| fallback.resource_key.clone()),
        share_url: None,
    }
}

fn google_link_target(id: &str, metadata: &Value, resource_key: Option<&str>) -> CloudFile {
    google_file_from_metadata(
        metadata,
        &CloudFile {
            provider: CloudProvider::GoogleDrive,
            id: id.to_string(),
            name: "GoogleDrive.docx".into(),
            remote_name: "GoogleDrive".into(),
            mime_type: None,
            parent_id: None,
            drive_id: None,
            e_tag: None,
            version: None,
            resource_key: resource_key.map(str::to_string),
            share_url: None,
        },
    )
}

async fn google_upload(token: &str, target: &CloudFile, name: &str, bytes: &[u8]) -> Result<CloudFile, String> {
    validate_upload(bytes)?;
    let metadata = google_metadata(token, &target.id, target.resource_key.as_deref()).await?;
    let current = google_file_from_metadata(&metadata, target);
    if target.version.as_ref().zip(current.version.as_ref()).is_some_and(|(old, new)| old != new) {
        return Err("This Google Drive file changed after it was opened. Reopen it before saving to avoid overwriting newer edits.".into());
    }
    let ext = extension(&current.remote_name);
    if current.mime_type.as_deref() == Some(GOOGLE_DOC) {
        return google_update_native_doc(token, &current, bytes).await;
    }
    if ext == "doc" {
        return google_create_docx(token, &current, name, bytes).await;
    }
    if current.mime_type.as_deref() != Some(GOOGLE_DOCX) && ext != "docx" {
        return Err("Direct Google Drive saving supports Google Docs and .docx files. Use Save As for this format.".into());
    }
    let url = format!(
        "https://www.googleapis.com/upload/drive/v3/files/{}?uploadType=media&supportsAllDrives=true&fields=id,name,mimeType,parents,version,resourceKey",
        path_escape(&current.id)
    );
    let mut headers = vec![("Authorization".into(), format!("Bearer {token}")), ("Content-Type".into(), GOOGLE_DOCX.into())];
    if let Some(key) = current.resource_key.as_deref() {
        headers.push(("X-Goog-Drive-Resource-Keys".into(), format!("{}/{key}", current.id)));
    }
    let saved = request("PATCH", &url, &headers, Some(bytes.to_vec()), MAX_API_BYTES).await?;
    Ok(google_file_from_metadata(&parse_json(&saved, "Google Drive")?, &current))
}

async fn google_update_native_doc(token: &str, target: &CloudFile, bytes: &[u8]) -> Result<CloudFile, String> {
    let boundary = format!("doc4me-{}", random_url_token(18)?);
    let body = google_multipart_body(&boundary, &json!({"mimeType": GOOGLE_DOC}), GOOGLE_DOCX, bytes);
    let url = format!(
        "https://www.googleapis.com/upload/drive/v3/files/{}?uploadType=multipart&supportsAllDrives=true&fields=id,name,mimeType,parents,version,resourceKey",
        path_escape(&target.id)
    );
    let mut headers =
        vec![("Authorization".into(), format!("Bearer {token}")), ("Content-Type".into(), format!("multipart/related; boundary={boundary}"))];
    if let Some(key) = target.resource_key.as_deref() {
        headers.push(("X-Goog-Drive-Resource-Keys".into(), format!("{}/{key}", target.id)));
    }
    let response = request("PATCH", &url, &headers, Some(body), MAX_API_BYTES).await?;
    let saved = google_file_from_metadata(&parse_json(&response, "Google Drive")?, target);
    if saved.mime_type.as_deref() != Some(GOOGLE_DOC) {
        return Err("Google Drive didn't keep this file in Google Docs format after saving.".into());
    }
    Ok(saved)
}

async fn google_create_docx(token: &str, source: &CloudFile, name: &str, bytes: &[u8]) -> Result<CloudFile, String> {
    let name = safe_docx_name(name)?;
    let boundary = format!("doc4me-{}", random_url_token(18)?);
    let parents: Vec<&str> = source.parent_id.iter().map(String::as_str).collect();
    let body = google_multipart_body(&boundary, &json!({"name": name, "mimeType": GOOGLE_DOCX, "parents": parents}), GOOGLE_DOCX, bytes);
    let url = "https://www.googleapis.com/upload/drive/v3/files?uploadType=multipart&supportsAllDrives=true&fields=id,name,mimeType,parents,version,resourceKey";
    let headers = [("Authorization".into(), format!("Bearer {token}")), ("Content-Type".into(), format!("multipart/related; boundary={boundary}"))];
    let response = request("POST", url, &headers, Some(body), MAX_API_BYTES).await?;
    Ok(google_file_from_metadata(&parse_json(&response, "Google Drive")?, source))
}

fn google_multipart_body(boundary: &str, metadata: &Value, media_type: &str, bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 1024);
    body.extend_from_slice(format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata}\r\n").as_bytes());
    body.extend_from_slice(format!("--{boundary}\r\nContent-Type: {media_type}\r\n\r\n").as_bytes());
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--").as_bytes());
    body
}

async fn onedrive_files(token: &str) -> Result<Vec<CloudFile>, String> {
    let url = "https://graph.microsoft.com/v1.0/me/drive/root/children?$top=100&$select=id,name,file,parentReference,eTag";
    let value = get_json(url, token, &[]).await?;
    Ok(value.get("value").and_then(Value::as_array).into_iter().flatten().filter_map(onedrive_file_from_list).collect())
}

fn onedrive_file_from_list(file: &Value) -> Option<CloudFile> {
    let id = file.get("id")?.as_str()?.to_string();
    let name = file.get("name")?.as_str()?.to_string();
    let mime_type = file.pointer("/file/mimeType").and_then(Value::as_str).map(str::to_string);
    (file.get("file").is_some() && supported_name(&name)).then_some(CloudFile {
        provider: CloudProvider::OneDrive,
        id,
        name: name.clone(),
        remote_name: name,
        mime_type,
        parent_id: file.pointer("/parentReference/id").and_then(Value::as_str).map(str::to_string),
        drive_id: file.pointer("/parentReference/driveId").and_then(Value::as_str).map(str::to_string),
        e_tag: file.get("eTag").and_then(Value::as_str).map(str::to_string),
        version: None,
        resource_key: None,
        share_url: None,
    })
}

async fn onedrive_download_item(token: &str, file: &CloudFile) -> Result<(String, Vec<u8>, CloudFile), String> {
    let endpoint = format!("https://graph.microsoft.com/v1.0/me/drive/items/{}", path_escape(&file.id));
    let fields = "id,name,file,parentReference,eTag,@microsoft.graph.downloadUrl";
    let url = microsoft_download_select_url(&endpoint, "$select", fields)?;
    let mut metadata = get_json(&url, token, &[]).await?;
    ensure_microsoft_download_url(token, &endpoint, &mut metadata, &[]).await?;
    onedrive_download_metadata(&metadata, file, None).await
}

async fn onedrive_download_share(token: &str, link: &str) -> Result<(String, Vec<u8>, CloudFile), String> {
    let metadata = onedrive_share_metadata(token, link, true).await?;
    let fallback = CloudFile {
        provider: CloudProvider::OneDrive,
        id: String::new(),
        name: "OneDrive".into(),
        remote_name: "OneDrive".into(),
        mime_type: None,
        parent_id: None,
        drive_id: None,
        e_tag: None,
        version: None,
        resource_key: None,
        share_url: Some(link.to_string()),
    };
    onedrive_download_metadata(&metadata, &fallback, Some(link)).await
}

async fn onedrive_download_metadata(metadata: &Value, fallback: &CloudFile, share_url: Option<&str>) -> Result<(String, Vec<u8>, CloudFile), String> {
    if metadata.get("file").is_none() {
        return Err("That OneDrive link points to a folder, not a document.".into());
    }
    let name = metadata.get("name").and_then(Value::as_str).unwrap_or(&fallback.remote_name).to_string();
    if !supported_name(&name) {
        return Err("Doc4Me can't open this OneDrive file format.".into());
    }
    let url =
        metadata.get("@microsoft.graph.downloadUrl").and_then(Value::as_str).ok_or("Microsoft Graph didn't return a temporary download link")?;
    validate_microsoft_download_url(url)?;
    // This Graph-issued URL is preauthenticated. Do not send the Microsoft OAuth bearer token to
    // its file host; browser CORS requires requesting the URL directly instead of `/content`.
    let bytes = request("GET", url, &[], None, MAX_DOCUMENT_BYTES).await?;
    if looks_like_html(&bytes) {
        return Err("OneDrive returned a sign-in page instead of a document.".into());
    }
    let target = onedrive_file_from_metadata(metadata, fallback, share_url);
    Ok((name, bytes, target))
}

fn onedrive_file_from_metadata(metadata: &Value, fallback: &CloudFile, share_url: Option<&str>) -> CloudFile {
    let name = metadata.get("name").and_then(Value::as_str).unwrap_or(&fallback.remote_name).to_string();
    CloudFile {
        provider: CloudProvider::OneDrive,
        id: metadata.get("id").and_then(Value::as_str).unwrap_or(&fallback.id).to_string(),
        name: name.clone(),
        remote_name: name,
        mime_type: metadata.pointer("/file/mimeType").and_then(Value::as_str).map(str::to_string),
        parent_id: metadata.pointer("/parentReference/id").and_then(Value::as_str).map(str::to_string).or_else(|| fallback.parent_id.clone()),
        drive_id: metadata.pointer("/parentReference/driveId").and_then(Value::as_str).map(str::to_string).or_else(|| fallback.drive_id.clone()),
        e_tag: metadata.get("eTag").and_then(Value::as_str).map(str::to_string),
        version: None,
        resource_key: None,
        share_url: share_url.map(str::to_string).or_else(|| fallback.share_url.clone()),
    }
}

async fn onedrive_share_metadata(token: &str, link: &str, include_download: bool) -> Result<Value, String> {
    let share_id = format!("u!{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(link.as_bytes()));
    let fields =
        if include_download { "id,name,file,parentReference,eTag,@microsoft.graph.downloadUrl" } else { "id,name,file,parentReference,eTag" };
    let endpoint = format!("https://graph.microsoft.com/v1.0/shares/{}/driveItem", path_escape(&share_id));
    let url = microsoft_download_select_url(&endpoint, "$select", fields)?;
    let extra = [("Prefer".into(), "redeemSharingLink".into())];
    let mut metadata = get_json(&url, token, &extra).await?;
    if include_download {
        ensure_microsoft_download_url(token, &endpoint, &mut metadata, &extra).await?;
    }
    Ok(metadata)
}

fn microsoft_download_select_url(endpoint: &str, parameter: &str, fields: &str) -> Result<String, String> {
    let mut url = Url::parse(endpoint).map_err(|_| "Microsoft Graph returned an invalid item URL.")?;
    url.query_pairs_mut().append_pair(parameter, fields);
    Ok(url.to_string())
}

async fn ensure_microsoft_download_url(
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
        if let Ok(value) = get_json(&url, token, extra).await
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

async fn onedrive_upload(token: &str, target: &CloudFile, name: &str, bytes: &[u8]) -> Result<CloudFile, String> {
    validate_upload(bytes)?;
    let metadata = if let Some(link) = &target.share_url {
        onedrive_share_metadata(token, link, false).await?
    } else {
        let item_url =
            target.drive_id.as_deref().map(|drive| format!("/drives/{}/items", path_escape(drive))).unwrap_or_else(|| "/me/drive/items".into());
        let url = format!("https://graph.microsoft.com/v1.0{item_url}/{}?$select=id,name,file,parentReference,eTag", path_escape(&target.id));
        get_json(&url, token, &[]).await?
    };
    if metadata.get("file").is_none() {
        return Err("That OneDrive item isn't a document.".into());
    }
    let current = onedrive_file_from_metadata(&metadata, target, target.share_url.as_deref());
    let is_legacy_doc = extension(&current.remote_name) == "doc";
    if target.e_tag.as_ref().zip(current.e_tag.as_ref()).is_some_and(|(old, new)| old != new) && !is_legacy_doc {
        return Err("This OneDrive file changed after it was opened. Reopen it before saving to avoid overwriting newer edits.".into());
    }
    let legacy_doc = extension(&current.remote_name) == "doc";
    let (url, method) = if legacy_doc {
        let parent = current.parent_id.as_deref().ok_or("OneDrive didn't return the source folder for this .doc file.")?;
        let name = safe_docx_name(name)?;
        let parent_url =
            current.drive_id.as_deref().map(|drive| format!("/drives/{}/items", path_escape(drive))).unwrap_or_else(|| "/me/drive/items".into());
        (
            format!(
                "https://graph.microsoft.com/v1.0{parent_url}/{}:/{}:/content?@microsoft.graph.conflictBehavior=fail",
                path_escape(parent),
                path_escape(&name)
            ),
            "PUT",
        )
    } else {
        if extension(&current.remote_name) != "docx" {
            return Err("Direct OneDrive saving supports .docx files. Use Save As for this format.".into());
        }
        let item_url =
            current.drive_id.as_deref().map(|drive| format!("/drives/{}/items", path_escape(drive))).unwrap_or_else(|| "/me/drive/items".into());
        (format!("https://graph.microsoft.com/v1.0{item_url}/{}/content", path_escape(&current.id)), "PUT")
    };
    let mut headers = vec![("Authorization".into(), format!("Bearer {token}")), ("Content-Type".into(), GOOGLE_DOCX.into())];
    if !legacy_doc && let Some(e_tag) = &current.e_tag {
        headers.push(("If-Match".into(), e_tag.clone()));
    }
    let response = request(method, &url, &headers, Some(bytes.to_vec()), MAX_API_BYTES).await?;
    let saved = parse_json(&response, "OneDrive")?;
    Ok(onedrive_file_from_metadata(&saved, &current, target.share_url.as_deref()))
}

fn parse_cloud_url(link: &str) -> Result<Url, String> {
    let link = link.trim();
    if link.len() > 8192 {
        return Err("The cloud link is too long.".into());
    }
    let normalized = if link.starts_with("https://") || link.starts_with("http://") { link.to_string() } else { format!("https://{link}") };
    let mut url = Url::parse(&normalized).map_err(|_| "Enter a valid Google Drive or OneDrive link.")?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return Err("Cloud links must use HTTPS and can't contain credentials or a custom port.".into());
    }
    url.set_fragment(None);
    provider_for_url(&url)?;
    Ok(url)
}

fn provider_for_url(url: &Url) -> Result<CloudProvider, String> {
    match url.host_str().unwrap_or_default().to_ascii_lowercase().as_str() {
        "drive.google.com" | "docs.google.com" => Ok(CloudProvider::GoogleDrive),
        "1drv.ms" | "onedrive.live.com" => Ok(CloudProvider::OneDrive),
        host if host.ends_with(".sharepoint.com") => Ok(CloudProvider::OneDrive),
        _ => Err("Use a Google Drive or OneDrive document link.".into()),
    }
}

fn google_id(url: &Url) -> Result<(String, Option<String>), String> {
    if url.host_str() == Some("docs.google.com") && !url.path().starts_with("/document/") {
        return Err("Doc4Me can open Google Docs documents, but not Google Sheets or Slides.".into());
    }
    let segments: Vec<_> = url.path_segments().into_iter().flatten().collect();
    let id = segments
        .windows(2)
        .find(|p| p[0] == "d")
        .map(|p| p[1].to_string())
        .or_else(|| url.query_pairs().find(|(key, _)| key == "id").map(|(_, value)| value.into_owned()))
        .ok_or("The Google Drive link doesn't contain a supported file ID.")?;
    validate_google_id(&id)?;
    let key = url.query_pairs().find(|(name, _)| name == "resourcekey").map(|(_, value)| value.into_owned());
    Ok((id, key))
}

fn validate_google_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 512 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) {
        Err("The Google Drive file ID is not valid.".into())
    } else {
        Ok(())
    }
}

fn validate_upload(bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() || bytes.len() as u64 > MAX_DOCUMENT_BYTES { Err("The cloud document is empty or exceeds 128 MiB.".into()) } else { Ok(()) }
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

fn supported_name(name: &str) -> bool {
    matches!(
        extension(name).as_str(),
        "docx" | "docm" | "dotx" | "dotm" | "doc" | "dot" | "odt" | "rtf" | "txt" | "md" | "html" | "htm" | "tex" | "json" | "xml"
    )
}

fn extension(name: &str) -> String {
    std::path::Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn validate_microsoft_download_url(url: &str) -> Result<(), String> {
    let parsed = Url::parse(url).map_err(|_| "Microsoft Graph returned an invalid download link.")?;
    if parsed.scheme() != "https" || parsed.host_str().is_none() || !parsed.username().is_empty() || parsed.password().is_some() {
        Err("Microsoft Graph returned an unsafe download URL.".into())
    } else {
        Ok(())
    }
}

fn looks_like_html(bytes: &[u8]) -> bool {
    let prefix = bytes.iter().copied().take(256).map(|b| b.to_ascii_lowercase()).collect::<Vec<_>>();
    let text = String::from_utf8_lossy(&prefix);
    let text = text.trim_start();
    text.starts_with("<!doctype html") || text.starts_with("<html") || text.starts_with("<head")
}

fn query_escape(value: &str) -> String {
    value
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect()
}

fn path_escape(value: &str) -> String {
    query_escape(value)
}

fn form_body(fields: &[(&str, &str)]) -> String {
    fields.iter().map(|(key, value)| format!("{}={}", query_escape(key), query_escape(value))).collect::<Vec<_>>().join("&")
}

fn google_mime_error(value: &Value) -> Option<String> {
    value.pointer("/error/message").and_then(Value::as_str).map(|s| s.chars().take(240).collect())
}

async fn get_json(url: &str, token: &str, extra: &[(String, String)]) -> Result<Value, String> {
    let mut headers = vec![("Authorization".into(), format!("Bearer {token}")), ("Accept".into(), "application/json".into())];
    headers.extend_from_slice(extra);
    let bytes = request("GET", url, &headers, None, MAX_API_BYTES).await?;
    let value = parse_json(&bytes, "cloud service")?;
    if let Some(message) = google_mime_error(&value) {
        return Err(format!("Cloud service request failed: {message}"));
    }
    Ok(value)
}

async fn request(method: &str, url: &str, headers: &[(String, String)], body: Option<Vec<u8>>, max_bytes: u64) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") || url.len() > 8192 || url.chars().any(char::is_control) {
        return Err("The cloud service returned an invalid HTTPS URL.".into());
    }
    let init = web_sys::RequestInit::new();
    init.set_mode(web_sys::RequestMode::Cors);
    init.set_method(method);
    let request_headers = web_sys::Headers::new().map_err(js_error)?;
    for (name, value) in headers {
        request_headers.set(name, value).map_err(js_error)?;
    }
    init.set_headers(&request_headers);
    if let Some(body) = body {
        init.set_body(&Uint8Array::from(body.as_slice()).into());
    }
    let request = web_sys::Request::new_with_str_and_init(url, &init).map_err(js_error)?;
    let window = web_sys::window().ok_or("no browser window")?;
    let response: web_sys::Response = JsFuture::from(window.fetch_with_request(&request)).await.map_err(js_error)?.dyn_into().map_err(js_error)?;
    let buffer = JsFuture::from(response.array_buffer().map_err(js_error)?).await.map_err(js_error)?;
    let bytes = Uint8Array::new(&buffer).to_vec();
    if bytes.len() as u64 > max_bytes {
        return Err("The cloud document exceeds the 128 MiB browser limit.".into());
    }
    if !response.ok() {
        let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        let message = value
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| value.get("error_description").and_then(Value::as_str))
            .or_else(|| value.get("error").and_then(Value::as_str))
            .map(|s| s.chars().take(240).collect::<String>());
        return Err(message.unwrap_or_else(|| format!("Cloud service answered {} {}", response.status(), response.status_text())));
    }
    Ok(bytes)
}

fn parse_json(bytes: &[u8], service: &str) -> Result<Value, String> {
    serde_json::from_slice(bytes).map_err(|_| format!("{service} returned unreadable data."))
}

fn string_property(value: &JsValue, property: &str) -> Result<Option<String>, String> {
    Reflect::get(value, &JsValue::from_str(property)).map(|v| v.as_string()).map_err(js_error)
}

fn number_property(value: &JsValue, property: &str) -> Result<Option<f64>, String> {
    Reflect::get(value, &JsValue::from_str(property)).map(|v| v.as_f64().or_else(|| v.as_string().and_then(|s| s.parse().ok()))).map_err(js_error)
}

fn js_error(error: JsValue) -> String {
    error.as_string().unwrap_or_else(|| format!("{error:?}"))
}
