//! Desktop Google Drive and OneDrive requests. The host owns OAuth and network access; the UI
//! keeps only the text and the current result while a request runs.

use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CloudProvider {
    GoogleDrive,
    OneDrive,
}

pub fn google_drive_scope(write_access: bool) -> &'static str {
    if write_access { "https://www.googleapis.com/auth/drive" } else { "https://www.googleapis.com/auth/drive.readonly" }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudFile {
    pub provider: CloudProvider,
    pub id: String,
    /// Name used by Doc4Me's file parser. Native Google Docs use a `.docx` suffix here.
    pub name: String,
    /// Actual name stored by the provider, without Doc4Me's synthetic Google Docs suffix.
    pub remote_name: String,
    pub mime_type: Option<String>,
    pub parent_id: Option<String>,
    /// Microsoft Graph drive containing the item, including items shared from another drive.
    pub drive_id: Option<String>,
    /// Microsoft Graph entity tag; prevents overwriting an externally changed file.
    pub e_tag: Option<String>,
    /// Google Drive version number, checked before uploading a replacement.
    pub version: Option<String>,
    /// Google Drive resource key from a restricted shared link.
    pub resource_key: Option<String>,
    /// Present for a link-opened OneDrive file; kept in memory only.
    pub share_url: Option<String>,
}

#[derive(Clone, Debug)]
pub enum CloudDriveAction {
    List(CloudProvider),
    Download(CloudFile),
    OpenLink(String),
    Save { file: CloudFile, name: String, bytes: Vec<u8> },
}

pub struct CloudDriveRequest {
    pub action: CloudDriveAction,
    pub google_client_id: String,
    pub onedrive_client_id: String,
}

pub enum CloudDriveResponse {
    Files { provider: CloudProvider, files: Vec<CloudFile> },
    Document { name: String, bytes: Vec<u8>, target: Option<CloudFile> },
    Saved { target: CloudFile },
}

pub type CloudDriveAnswer = Result<CloudDriveResponse, String>;
pub type CloudDriveHook = Box<dyn Fn(CloudDriveRequest) -> Receiver<CloudDriveAnswer>>;

#[derive(Default)]
pub struct State {
    pub link: String,
    pub files: Vec<CloudFile>,
    pub provider: Option<CloudProvider>,
    pub pending: Option<Receiver<CloudDriveAnswer>>,
    pub error: Option<String>,
}

impl State {
    pub fn start(&mut self, hook: Option<&CloudDriveHook>, request: CloudDriveRequest) {
        self.error = None;
        match &request.action {
            CloudDriveAction::List(provider) => {
                self.provider = Some(*provider);
                self.files.clear();
            }
            CloudDriveAction::OpenLink(_) => {
                self.provider = None;
                self.files.clear();
            }
            CloudDriveAction::Download(_) => {}
            CloudDriveAction::Save { .. } => {}
        }
        self.pending = hook.map(|run| run(request));
        if self.pending.is_none() {
            self.error = Some("Cloud files aren't available in this build.".into());
        }
    }

    pub fn poll(&mut self) -> Option<CloudDriveAnswer> {
        let rx = self.pending.as_ref()?;
        let result = match rx.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("The cloud request stopped before it finished.".into())),
        }?;
        self.pending = None;
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::google_drive_scope;

    #[test]
    fn google_drive_scopes_for_opening_and_saving() {
        assert_eq!(google_drive_scope(false), "https://www.googleapis.com/auth/drive.readonly");
        assert_eq!(google_drive_scope(true), "https://www.googleapis.com/auth/drive");
    }
}
