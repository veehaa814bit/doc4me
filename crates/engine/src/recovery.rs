//! Local desktop recovery. Encoding and file I/O run on a worker, outside typing.
use crate::{CmdError, CmdResult, Session};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryInfo {
    pub id: String,
    pub name: String,
    pub saved_at: String,
}

#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(not(target_arch = "wasm32"))]
use desktop::{Applied, Request};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use desktop::{DocRecovery, Recovery, Slot};

impl Session {
    /// The desktop host supplies the profile folder and a thread-safe wakeup.
    /// Headless sessions and the browser never write recovery files implicitly.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn enable_recovery(&mut self, root: std::path::PathBuf, wake: std::sync::Arc<dyn Fn() + Send + Sync>) -> Result<(), String> {
        self.recovery = Some(Recovery::start(root, wake)?);
        Ok(())
    }
    /// The copies earlier runs left: not those the open documents keep.
    pub fn recovery_documents(&self) -> Vec<RecoveryInfo> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(r) = &self.recovery {
            let kept: Vec<&str> = self.recovery_slots().filter_map(|(_, _, slot)| slot.id.as_deref()).chain(r.closing()).collect();
            return r.documents.iter().filter(|d| !kept.contains(&d.id.as_str())).cloned().collect();
        }
        Vec::new()
    }
    pub fn recovery_ready(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(r) = &self.recovery {
            return r.ready;
        }
        false
    }
    pub fn recovery_busy(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(r) = &self.recovery {
            return r.busy;
        }
        false
    }
    pub fn recovery_error(&self) -> Option<&str> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(r) = &self.recovery {
            return r.error.as_deref();
        }
        None
    }
    /// Called every frame: takes in the worker's answer, opens a restored copy, and queues the
    /// next job. Every open document's copy is kept, the parked ones' too, without making them
    /// active; a document is cloned only when its copy is due.
    pub fn recovery_tick(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(mut r) = self.recovery.take() else { return };
            if let Some(answer) = r.receive(false) {
                self.apply_recovery(&mut r, answer);
            }
            if let Err(e) = r.tick(self.recovery_docs(), std::time::Instant::now()) {
                r.error = Some(e);
            }
            if let Some(e) = &r.error {
                self.status = e.clone();
            }
            self.recovery = Some(r);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_recovery(&mut self, r: &mut Recovery, answer: Applied) {
        if let Applied::Loaded(snapshot, request) = answer {
            // A restored copy opens as another document, or replaces the untouched blank one that
            // asked for it, so no work is ever replaced. It keeps its copy in the record it came
            // from, and has no path.
            let id = snapshot.info.id;
            let blank = (self.document_id(), self.rev()) == (request.document, request.revision);
            if request.replace && blank && self.password.is_none() {
                self.set_document(snapshot.document);
            } else if let Err(e) = self.add_document(snapshot.document) {
                r.error = Some(e.to_string());
                return;
            }
            self.dirty = true;
            let rev = self.rev();
            self.recovery_slot.adopt(id, rev);
            return;
        }
        for d in self.recovery_docs() {
            if !matches!(&answer, Applied::Failed { document, .. } if *document != d.id) {
                d.slot.apply(&answer);
            }
        }
    }
    pub fn recovery_wait(&self) -> Option<std::time::Duration> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(r) = &self.recovery {
            return r.wait(self.recovery_slots());
        }
        None
    }
    /// Waits for recovery to finish anything already under way, then deletes the copies no open
    /// document needs: closed documents', and those of documents saved or protected since their
    /// last copy. A desktop host calls this right before the process ends; otherwise a document
    /// saved or closed just before would be offered for recovery at the next start.
    pub fn finish_recovery(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(mut r) = self.recovery.take() {
            if let Some(answer) = r.receive(true) {
                self.apply_recovery(&mut r, answer);
            }
            let mut unneeded: Vec<String> = r.closing().map(str::to_string).collect();
            unneeded.extend(self.recovery_slots().filter(|(wants, ..)| !wants).filter_map(|(_, _, slot)| slot.id.clone()));
            for id in unneeded {
                if let Err(e) = self.purge_recovery(&mut r, &id) {
                    log::warn!("recovery: {e}");
                }
            }
            self.recovery = Some(r);
        }
    }
    /// Only an explicit protect/save action waits for the worker and removes plaintext copies.
    /// A failure prevents applying the password; typing never waits.
    pub(crate) fn clear_recovery_before_password(&mut self) -> Result<(), CmdError> {
        self.discard_recovery_copy().map_err(CmdError::Failed)
    }
    /// The user let the active document go without saving ("Don't Save", or closing the app):
    /// remove its copy so the next launch doesn't offer it. Waits for the worker; another copy is
    /// made only after a further edit.
    pub fn discard_recovery_copy(&mut self) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(mut r) = self.recovery.take() {
            let result = match self.recovery_slot.id.clone() {
                Some(id) => self.purge_recovery(&mut r, &id),
                None => Ok(()),
            };
            self.recovery = Some(r);
            result?;
            self.recovery_slot.revision = Some(self.rev());
        }
        Ok(())
    }
    /// Waits out the job under way (it may be this copy being written), then deletes record `id`.
    #[cfg(not(target_arch = "wasm32"))]
    fn purge_recovery(&mut self, r: &mut Recovery, id: &str) -> Result<(), String> {
        match r.receive(true) {
            Some(Applied::Loaded(..)) => return Err("finish recovery before protecting this document".into()),
            Some(answer) => self.apply_recovery(r, answer),
            None => {}
        }
        r.discard(id)?;
        let answer = r.receive(true).ok_or("recovery worker is unavailable")?;
        let done = matches!(answer, Applied::Discarded(_));
        self.apply_recovery(r, answer);
        if !done {
            return Err(r.error.clone().unwrap_or_else(|| "the recovery copy could not be removed".into()));
        }
        Ok(())
    }
    pub(crate) fn recover(&mut self, v: &Value) -> CmdResult {
        let restore = v.get("restore");
        let discard = v.get("discard");
        let reclaim = v.get("reclaimBackups").or_else(|| v.get("reclaim"));
        let refresh = v.get("refresh");
        if [restore, discard, reclaim, refresh].into_iter().flatten().count() > 1 {
            return Err(CmdError::Params("choose one recovery action".into()));
        }
        if restore.is_some() || discard.is_some() || reclaim.is_some() || refresh.is_some() {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let request = Request { document: self.document_id(), revision: self.rev(), replace: self.is_untouched_blank() };
                // Only listed copies: never one an open document keeps.
                let listed = self.recovery_documents();
                let known = |id: &Value, what: &str| -> Result<String, CmdError> {
                    let id = id.as_str().ok_or_else(|| CmdError::Params(format!("{what} must be a recovery id")))?;
                    if listed.iter().any(|d| d.id == id) { Ok(id.to_string()) } else { Err(CmdError::Failed("no such recovery copy".into())) }
                };
                let r = self.recovery.as_mut().ok_or_else(|| CmdError::Disabled("local recovery requires the desktop host".into()))?;
                if let Some(id) = restore {
                    r.restore(&known(id, "restore")?, request).map_err(CmdError::Failed)?;
                } else if let Some(id) = discard {
                    r.discard(&known(id, "discard")?).map_err(CmdError::Failed)?;
                } else if let Some(value) = reclaim {
                    if value.as_bool() != Some(true) {
                        return Err(CmdError::Params("reclaim must be true".into()));
                    }
                    r.reclaim().map_err(CmdError::Failed)?;
                } else if refresh.and_then(Value::as_bool) == Some(true) {
                    r.refresh().map_err(CmdError::Failed)?;
                } else {
                    return Err(CmdError::Params("refresh must be true".into()));
                }
            }
            #[cfg(target_arch = "wasm32")]
            return Err(CmdError::Disabled("local recovery is available on desktop only".into()));
        }
        #[cfg(not(target_arch = "wasm32"))]
        let reclaimed = self.recovery.as_ref().and_then(|recovery| recovery.reclaimed);
        #[cfg(target_arch = "wasm32")]
        let reclaimed: Option<usize> = None;
        #[cfg(not(target_arch = "wasm32"))]
        let retained = self.recovery.as_ref().map(|recovery| recovery.retained()).unwrap_or(0);
        #[cfg(target_arch = "wasm32")]
        let retained = 0;
        Ok(json!({
            "enabled": self.recovery_ready(), "busy": self.recovery_busy(), "documents": self.recovery_documents(),
            "error": self.recovery_error(), "reclaimedBackups": reclaimed, "retainedBackupCount": retained
        }))
    }
}
