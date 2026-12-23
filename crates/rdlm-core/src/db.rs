//! Per-item JSON persistence layout (the `download_db`
//! directory structure):
//!
//! ```text
//! <db_root>/
//!   last_id.txt
//!   list/<id>.json       DownloadItem
//!   parts/<id>.json      Vec<PartState>
//!   segments/<id>.json   Vec<SegmentState> (HLS)
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;

use rdlm_storage::JsonStore;

use crate::models::{DownloadItem, PartState, SegmentState};
use crate::queue::QueueSettings;

#[derive(Debug)]
pub struct DownloadDb {
    list: JsonStore,
    parts: JsonStore,
    segments: JsonStore,
    root: PathBuf,
    state: JsonStore,
}

impl DownloadDb {
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        let list = JsonStore::new(root.join("list"))?;
        let parts = JsonStore::new(root.join("parts"))?;
        let segments = JsonStore::new(root.join("segments"))?;
        fs::create_dir_all(&root)?;
        let state = JsonStore::new(&root)?;
        Ok(DownloadDb {
            list,
            parts,
            segments,
            root,
            state,
        })
    }

    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    pub fn load_queue(&self) -> io::Result<Option<QueueSettings>> {
        self.state.load("queue.json")
    }

    pub fn save_queue(&self, settings: &QueueSettings) -> io::Result<()> {
        self.state.save("queue.json", settings)
    }

    /// Allocates the next id from the `last_id.txt` counter.
    fn next_id(&self) -> io::Result<u64> {
        let id = self
            .last_id()?
            .checked_add(1)
            .expect("download id overflow");
        self.list.save_text("last_id.txt", &id.to_string())?;
        Ok(id)
    }

    fn last_id(&self) -> io::Result<u64> {
        let text = self.list.read_text("last_id.txt")?;
        Ok(text.and_then(|t| t.trim().parse().ok()).unwrap_or(0))
    }

    fn item_name(id: u64) -> String {
        format!("{id}.json")
    }

    fn parts_name(id: u64) -> String {
        format!("{id}.json")
    }

    fn segments_name(id: u64) -> String {
        format!("{id}.json")
    }

    pub fn save_item(&self, item: &DownloadItem) -> io::Result<()> {
        let mut stored = item.clone();
        // Browser session credentials must not survive on disk.
        stored.headers.retain(|name, _| {
            !matches!(
                name.to_ascii_lowercase().as_str(),
                "cookie" | "authorization" | "proxy-authorization"
            )
        });
        self.list.save(&Self::item_name(item.id), &stored)
    }

    pub fn load_item(&self, id: u64) -> io::Result<Option<DownloadItem>> {
        self.list.load(&Self::item_name(id))
    }

    pub fn list_items(&self) -> io::Result<Vec<DownloadItem>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.list.dir())? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let name = match path.file_stem().and_then(|s| s.to_str()) {
                Some(s) => s.to_owned(),
                None => continue,
            };
            if name == "last_id" {
                continue;
            }
            let id: u64 = match name.parse() {
                Ok(id) => id,
                Err(_) => continue,
            };
            if let Some(item) = self.list.load(&Self::item_name(id))? {
                out.push(item);
            }
        }
        out.sort_by_key(|i: &DownloadItem| i.id);
        Ok(out)
    }

    pub fn delete_item(&self, id: u64) -> io::Result<()> {
        // Item metadata is the deletion commit marker, not the first step.
        self.delete_segments(id)?;
        self.delete_parts(id)?;
        self.list.delete(&Self::item_name(id))
    }

    pub fn save_parts(&self, id: u64, parts: &BTreeMap<i32, PartState>) -> io::Result<()> {
        let value: Vec<&PartState> = parts.values().collect();
        self.parts.save(&Self::parts_name(id), &value)
    }

    pub fn load_parts(&self, id: u64) -> io::Result<Option<Vec<PartState>>> {
        self.parts.load::<Vec<PartState>>(&Self::parts_name(id))
    }

    pub fn delete_parts(&self, id: u64) -> io::Result<()> {
        self.parts.delete(&Self::parts_name(id))
    }

    pub fn save_segments(&self, id: u64, segments: &BTreeMap<i64, SegmentState>) -> io::Result<()> {
        let value: Vec<&SegmentState> = segments.values().collect();
        self.segments.save(&Self::segments_name(id), &value)
    }

    pub fn load_segments(&self, id: u64) -> io::Result<Option<Vec<SegmentState>>> {
        self.segments
            .load::<Vec<SegmentState>>(&Self::segments_name(id))
    }

    pub fn delete_segments(&self, id: u64) -> io::Result<()> {
        self.segments.delete(&Self::segments_name(id))
    }

    pub fn insert_item(&self, mut item: DownloadItem) -> io::Result<u64> {
        let id = self.next_id()?;
        item.id = id;
        self.save_item(&item)?;
        Ok(id)
    }
}
