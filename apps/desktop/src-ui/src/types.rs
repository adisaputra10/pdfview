use crate::tauri_api::PdfMetadata;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentFileEntry {
    pub path: String,
    pub name: String,
    pub pages: u32,
    pub size_bytes: u64,
    pub opened_at: String,
    pub starred: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpenTab {
    pub id: String,
    /// File the user opened; used for recents and duplicate-tab detection.
    pub original_path: String,
    /// Where Ctrl+S writes. `None` means there is no permanent file yet (Save As).
    pub save_path: Option<String>,
    /// Working file whose content matches what is on disk. Never the user's own file.
    pub saved_path: Option<String>,
    pub meta: PdfMetadata,
    pub undo_stack: Vec<String>,
    pub redo_stack: Vec<String>,
    pub dirty: bool,
    pub initial_tool: Option<String>,
    /// Page order / rotation changes shown in the viewer but not yet written to a file.
    pub pending_pages: Option<Vec<OrganizeGridItem>>,
}

impl OpenTab {
    pub fn refresh_dirty(&mut self) {
        self.dirty = self.pending_pages.is_some()
            || self.saved_path.as_deref() != Some(self.meta.file_path.as_str());
    }

    /// Switch to another working version while keeping the document's display name.
    pub fn show_version(&mut self, mut meta: PdfMetadata) {
        meta.file_name = std::mem::take(&mut self.meta.file_name);
        self.meta = meta;
        self.refresh_dirty();
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrganizeGridItem {
    pub id: String,
    pub source_page: u32,
    pub rotate_delta: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusKind {
    Idle,
    Ok,
    Err,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusMsg {
    pub kind: StatusKind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedSessionTab {
    pub original_path: String,
    pub working_path: String,
    pub file_name: String,
    pub dirty: bool,
    #[serde(default)]
    pub save_path: Option<String>,
    #[serde(default)]
    pub pending_pages: Option<Vec<OrganizeGridItem>>,
}
