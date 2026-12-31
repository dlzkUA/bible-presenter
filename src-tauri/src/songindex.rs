//! What the song list, the collection picker and song search need from every
//! song, kept in memory and refreshed per file only when the file changed.
//!
//! Reading and parsing every song file on each call made a large library (a
//! ProPresenter import of 1,000+ songs) slow: opening a song re-read the whole
//! folder just to fill the collection picker.

use crate::store::read_json_safe;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Clone)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub collection: String,
    /// Title, and title with lyrics, prepared for search (bible::search_norm).
    title_text: String,
    pub text: String,
    /// The song's lyrics as stored (for search snippets).
    pub lines: Vec<String>,
    pub fingerprint: String,
    stamp: (SystemTime, u64),
}

type Index = HashMap<String, Arc<Entry>>;
static INDEXES: Lazy<Mutex<HashMap<PathBuf, Index>>> = Lazy::new(|| Mutex::new(HashMap::new()));

fn entry_for(id: &str, path: &Path, stamp: (SystemTime, u64)) -> Option<Entry> {
    let d: Value = read_json_safe(path)?;
    let s = |k: &str| d.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut lines = Vec::new();
    for sec in d.get("sections").and_then(|a| a.as_array()).map(|a| a.as_slice()).unwrap_or(&[]) {
        for sl in sec.get("slides").and_then(|a| a.as_array()).map(|a| a.as_slice()).unwrap_or(&[]) {
            for l in sl.as_str().unwrap_or("").lines() {
                let l = l.trim();
                if !l.is_empty() {
                    lines.push(l.to_string());
                }
            }
        }
    }
    let title = s("title");
    let title_text = crate::bible::search_norm(&title);
    let text = format!("{title_text} {}", crate::bible::search_norm(&lines.join("\n")));
    Some(Entry {
        id: id.to_string(),
        collection: s("collection"),
        fingerprint: crate::library::song_fingerprint(&d),
        title,
        title_text,
        text,
        lines,
        stamp,
    })
}

/// Every song in `dir`, sorted by file name as before.
pub fn entries(dir: &Path) -> Vec<Arc<Entry>> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<(String, (SystemTime, u64))> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let id = name.strip_suffix(".json")?.to_string();
            let m = e.metadata().ok()?;
            Some((id, (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len())))
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut all = INDEXES.lock();
    let idx = all.entry(dir.to_path_buf()).or_default();
    let mut fresh: Index = HashMap::with_capacity(files.len());
    let mut out = Vec::with_capacity(files.len());
    for (id, stamp) in files {
        let e = match idx.remove(&id) {
            Some(e) if e.stamp == stamp => Some(e),
            _ => entry_for(&id, &dir.join(format!("{id}.json")), stamp).map(Arc::new),
        };
        if let Some(e) = e {
            out.push(e.clone());
            fresh.insert(id, e);
        }
    }
    *idx = fresh;
    out
}

/// A song just written: read it again next time even if the clock or the
/// file system gave it the same time stamp as before.
pub fn forget(dir: &Path, id: &str) {
    if let Some(idx) = INDEXES.lock().get_mut(dir) {
        idx.remove(id);
    }
}

/// Songs whose title or lyrics contain every word of `query` (case,
/// punctuation and the kind of apostrophe ignored), titles first; with the first matching lyric line.
pub fn search(dir: &Path, query: &str, limit: usize) -> Vec<Value> {
    let needle = crate::bible::search_norm(query);
    let words: Vec<&str> = needle.split(' ').filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u8, Arc<Entry>)> = entries(dir)
        .into_iter()
        .filter(|e| words.iter().all(|w| e.text.contains(w)))
        .map(|e| {
            // Title, then the exact phrase in the lyrics, then the words anywhere.
            let rank = if words.iter().all(|w| e.title_text.contains(w)) { 0 } else if e.text.contains(&needle) { 1 } else { 2 };
            (rank, e)
        })
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.title.to_lowercase().cmp(&b.1.title.to_lowercase())));
    hits.into_iter()
        .take(limit)
        .map(|(rank, e)| {
            let line = if rank == 0 {
                String::new()
            } else {
                // The line that has the most of the words, the first of equals.
                let score = |l: &String| {
                    let l = crate::bible::search_norm(l);
                    words.iter().filter(|w| l.contains(**w)).count()
                };
                e.lines.iter().rev().max_by_key(|l| score(l)).cloned().unwrap_or_default()
            };
            serde_json::json!({ "id": e.id, "title": e.title, "collection": e.collection, "line": line })
        })
        .collect()
}
