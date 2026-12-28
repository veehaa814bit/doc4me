//! What a reader kept of the file a document was opened from, for that format's writer: opaque
//! here, since only the OpenDocument reader and writer (`doc4me-formats`) know what it is.

use std::any::Any;
use std::sync::Arc;

/// What was kept, if anything. Not part of the document: never saved, and ignored by `==`.
#[derive(Clone, Default)]
pub struct Kept(Option<Arc<dyn Any + Send + Sync>>);

impl Kept {
    pub fn new<T: Any + Send + Sync>(kept: T) -> Kept {
        Kept(Some(Arc::new(kept)))
    }
    /// What was kept, when it is a `T`.
    pub fn get<T: Any + Send + Sync>(&self) -> Option<&T> {
        self.0.as_ref()?.downcast_ref()
    }
}

impl std::fmt::Debug for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Kept(..)" } else { "Kept" })
    }
}

impl PartialEq for Kept {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
