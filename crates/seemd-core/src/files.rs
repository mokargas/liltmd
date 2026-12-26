//! File loading, atomic saves, external-change detection and crash recovery.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::document::DiskStamp;
use crate::error::{CoreError, Result};
use crate::text::fnv1a64;

pub const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

/// Current wall-clock time in milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn mtime_ms(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Contents of a loaded text file.
#[derive(Debug, Clone)]
pub struct LoadedFile {
    pub text: String,
    pub bom: bool,
    pub stamp: DiskStamp,
}

/// Read a UTF-8 Markdown file, stripping a leading BOM if present.
pub fn load_file(path: &Path) -> Result<LoadedFile> {
    let bytes = fs::read(path).map_err(|source| CoreError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let meta = fs::metadata(path).ok();
    let (bom, content) = if bytes.starts_with(UTF8_BOM) {
        (true, &bytes[UTF8_BOM.len()..])
    } else {
        (false, bytes.as_slice())
    };
    if content.starts_with(&[0xFF, 0xFE]) || content.starts_with(&[0xFE, 0xFF]) {
        return Err(CoreError::Decode {
            path: path.to_path_buf(),
            message: "UTF-16 encoded files are not supported; convert the file to UTF-8 first"
                .into(),
        });
    }
    if content.contains(&0) {
        return Err(CoreError::Decode {
            path: path.to_path_buf(),
            message: "the file appears to be binary".into(),
        });
    }
    let text = std::str::from_utf8(content)
        .map_err(|e| CoreError::Decode {
            path: path.to_path_buf(),
            message: format!("invalid UTF-8 at byte {}", e.valid_up_to()),
        })?
        .to_string();
    let mut stamp = DiskStamp::from_bytes(&bytes, None);
    stamp.mtime_ms = meta.as_ref().map(mtime_ms).unwrap_or(0);
    Ok(LoadedFile { text, bom, stamp })
}

/// Result of checking a file against a previously recorded stamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExternalStatus {
    Unchanged,
    /// The file content changed on disk (new stamp).
    Changed(DiskStamp),
    /// The file no longer exists on disk.
    Missing,
    /// The file could not be read (e.g. permission denied, transient lock).
    Unreadable(String),
}

/// Compare the file on disk with `known`. Uses cheap metadata comparison
/// first and only reads/hashes the file when metadata differs.
pub fn check_external(path: &Path, known: &DiskStamp) -> ExternalStatus {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return ExternalStatus::Missing,
        Err(e) => return ExternalStatus::Unreadable(e.to_string()),
    };
    if meta.len() == known.len && mtime_ms(&meta) == known.mtime_ms {
        return ExternalStatus::Unchanged;
    }
    match fs::read(path) {
        Ok(bytes) => {
            let mut stamp = DiskStamp::from_bytes(&bytes, None);
            stamp.mtime_ms = mtime_ms(&meta);
            if stamp.hash == known.hash && stamp.len == known.len {
                ExternalStatus::Unchanged
            } else {
                ExternalStatus::Changed(stamp)
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => ExternalStatus::Missing,
        Err(e) => ExternalStatus::Unreadable(e.to_string()),
    }
}

static SAVE_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Atomically write `text` to `path`: write to a temporary file in the same
/// directory, flush and sync it, then rename over the destination. A crash
/// never leaves a half-written destination file.
pub fn atomic_save(path: &Path, text: &str, bom: bool) -> Result<DiskStamp> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "document".to_string());
    let counter = SAVE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp_name = format!(".{file_name}.seemd-{}-{counter}.tmp", std::process::id());
    let tmp_path = parent.join(tmp_name);

    let io_err = |source: std::io::Error| CoreError::Io {
        path: path.to_path_buf(),
        source,
    };

    let mut bytes = Vec::with_capacity(text.len() + 3);
    if bom {
        bytes.extend_from_slice(UTF8_BOM);
    }
    bytes.extend_from_slice(text.as_bytes());

    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(e));
    }

    // Preserve permissions of an existing destination where possible.
    #[cfg(unix)]
    if let Ok(meta) = fs::metadata(path) {
        let _ = fs::set_permissions(&tmp_path, meta.permissions());
    }

    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(e));
    }

    // Best-effort directory sync so the rename itself is durable.
    #[cfg(unix)]
    if let Ok(dir) = fs::File::open(parent) {
        let _ = dir.sync_all();
    }

    let mtime = fs::metadata(path).map(|m| mtime_ms(&m)).unwrap_or(0);
    Ok(DiskStamp {
        len: bytes.len() as u64,
        mtime_ms: mtime,
        hash: fnv1a64(&bytes),
    })
}

// ---------------------------------------------------------------------------
// Crash recovery
// ---------------------------------------------------------------------------

/// A recovery snapshot persisted for a dirty document.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecoverySnapshot {
    pub key: String,
    pub path: Option<PathBuf>,
    pub title: String,
    pub text: String,
    pub saved_at_ms: u64,
    /// Disk baseline when the snapshot was taken.
    pub disk_hash: Option<u64>,
    pub disk_len: Option<u64>,
    pub disk_mtime_ms: Option<u64>,
    /// Whether the document had unsaved changes at snapshot time.
    pub dirty: bool,
}

/// Directory-backed store of recovery snapshots, one JSON file per document.
#[derive(Debug, Clone)]
pub struct RecoveryStore {
    dir: PathBuf,
}

impl RecoveryStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Default recovery directory (`<data dir>/seemd/recovery`, overridable
    /// with the `SEEMD_DATA_DIR` environment variable for tests/portable use).
    pub fn default_dir() -> PathBuf {
        if let Ok(dir) = std::env::var("SEEMD_DATA_DIR") {
            if !dir.is_empty() {
                return PathBuf::from(dir).join("recovery");
            }
        }
        let base = dirs::data_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("seemd");
        base.join("recovery")
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn snapshot_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.json"))
    }

    /// Persist a snapshot atomically.
    pub fn write_snapshot(&self, snap: &RecoverySnapshot) -> Result<()> {
        fs::create_dir_all(&self.dir).map_err(|e| {
            CoreError::Recovery(format!(
                "cannot create recovery directory {}: {e}",
                self.dir.display()
            ))
        })?;
        let json = serde_json::to_vec(snap)?;
        let path = self.snapshot_path(&snap.key);
        let tmp = self.dir.join(format!(".{}.tmp", snap.key));
        fs::write(&tmp, &json)
            .map_err(|e| CoreError::Recovery(format!("cannot write recovery snapshot: {e}")))?;
        fs::rename(&tmp, &path)
            .map_err(|e| CoreError::Recovery(format!("cannot commit recovery snapshot: {e}")))?;
        Ok(())
    }

    /// Remove a snapshot (after a clean save or explicit discard).
    pub fn remove_snapshot(&self, key: &str) -> Result<()> {
        let path = self.snapshot_path(key);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(CoreError::Recovery(format!("cannot remove snapshot: {e}"))),
        }
    }

    /// List all readable snapshots, newest first. Corrupt files are skipped.
    pub fn list_snapshots(&self) -> Vec<RecoverySnapshot> {
        let mut out = Vec::new();
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return out;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else { continue };
            if let Ok(snap) = serde_json::from_slice::<RecoverySnapshot>(&bytes) {
                out.push(snap);
            }
        }
        out.sort_by_key(|s| std::cmp::Reverse(s.saved_at_ms));
        out
    }

    /// Remove snapshots that are clean or older than `max_age_ms`.
    pub fn prune(&self, now: u64, max_age_ms: u64) {
        for snap in self.list_snapshots() {
            let expired = now.saturating_sub(snap.saved_at_ms) > max_age_ms;
            if !snap.dirty || expired {
                let _ = self.remove_snapshot(&snap.key);
            }
        }
    }
}

/// Stable recovery key for a document. Saved documents are keyed by their
/// normalized path so snapshots survive restarts; untitled documents use a
/// per-session id.
pub fn recovery_key(path: Option<&Path>, doc_id: u64) -> String {
    match path {
        Some(p) => {
            let normalized = p.to_string_lossy().replace('\\', "/").to_lowercase();
            format!("file-{:016x}", fnv1a64(normalized.as_bytes()))
        }
        None => format!("untitled-{doc_id:016x}"),
    }
}

/// Whether a recovery snapshot represents work that is missing from disk.
pub fn needs_recovery(snap: &RecoverySnapshot) -> bool {
    if !snap.dirty {
        return false;
    }
    let Some(path) = &snap.path else {
        return !snap.text.is_empty();
    };
    match fs::read(path) {
        Ok(bytes) => {
            let content = if bytes.starts_with(UTF8_BOM) {
                &bytes[UTF8_BOM.len()..]
            } else {
                bytes.as_slice()
            };
            // If the file on disk already contains exactly the snapshot text
            // there is nothing to recover.
            content != snap.text.as_bytes()
        }
        Err(_) => !snap.text.is_empty(),
    }
}

/// Build a snapshot from document state.
pub fn make_snapshot(
    key: String,
    path: Option<PathBuf>,
    title: String,
    text: String,
    disk: Option<&DiskStamp>,
    dirty: bool,
) -> RecoverySnapshot {
    RecoverySnapshot {
        key,
        path,
        title,
        text,
        saved_at_ms: now_ms(),
        disk_hash: disk.map(|d| d.hash),
        disk_len: disk.map(|d| d.len),
        disk_mtime_ms: disk.map(|d| d.mtime_ms),
        dirty,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_save_and_load_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.md");
        let text = "# Héllo\n\nBody with trailing spaces  \n";
        let stamp = atomic_save(&path, text, true).unwrap();
        let loaded = load_file(&path).unwrap();
        assert!(loaded.bom);
        assert_eq!(loaded.text, text);
        assert_eq!(loaded.stamp.hash, stamp.hash);
        assert_eq!(loaded.stamp.len, stamp.len);
        // No temp files left behind.
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn overwriting_preserves_new_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("doc.md");
        atomic_save(&path, "first", false).unwrap();
        atomic_save(&path, "second version", false).unwrap();
        assert_eq!(load_file(&path).unwrap().text, "second version");
    }

    #[test]
    fn load_rejects_invalid_utf8_and_binary() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("bad.md");
        fs::write(&bad, [0xFF, 0xFE, 0x41]).unwrap();
        assert!(matches!(load_file(&bad), Err(CoreError::Decode { .. })));
        let binary = dir.path().join("bin.md");
        fs::write(&binary, [0x41, 0x00, 0x42]).unwrap();
        assert!(matches!(load_file(&binary), Err(CoreError::Decode { .. })));
        let invalid = dir.path().join("invalid.md");
        fs::write(&invalid, [0x41, 0xC3, 0x28]).unwrap();
        assert!(matches!(load_file(&invalid), Err(CoreError::Decode { .. })));
    }

    #[test]
    fn external_change_detection() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("watch.md");
        atomic_save(&path, "one", false).unwrap();
        let known = load_file(&path).unwrap().stamp;
        assert_eq!(check_external(&path, &known), ExternalStatus::Unchanged);
        // Change content and make sure the mtime differs enough.
        fs::write(&path, "two changed").unwrap();
        match check_external(&path, &known) {
            ExternalStatus::Changed(stamp) => assert_eq!(stamp.len, 11),
            other => panic!("expected change, got {other:?}"),
        }
        fs::remove_file(&path).unwrap();
        assert_eq!(check_external(&path, &known), ExternalStatus::Missing);
    }

    #[test]
    fn recovery_store_round_trip_and_prune() {
        let dir = tempfile::tempdir().unwrap();
        let store = RecoveryStore::new(dir.path().join("recovery"));
        let snap = make_snapshot(
            "untitled-1".into(),
            None,
            "Untitled".into(),
            "draft".into(),
            None,
            true,
        );
        store.write_snapshot(&snap).unwrap();
        let list = store.list_snapshots();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].text, "draft");
        store.remove_snapshot("untitled-1").unwrap();
        assert!(store.list_snapshots().is_empty());
        // Prune removes clean and expired snapshots.
        let mut old = snap.clone();
        old.key = "old".into();
        old.saved_at_ms = 10;
        store.write_snapshot(&old).unwrap();
        let mut clean = snap.clone();
        clean.key = "clean".into();
        clean.dirty = false;
        store.write_snapshot(&clean).unwrap();
        store.prune(now_ms(), 1_000);
        assert!(store.list_snapshots().is_empty());
    }

    #[test]
    fn needs_recovery_compares_with_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("doc.md");
        fs::write(&path, "on disk").unwrap();
        let mut snap = make_snapshot(
            "k".into(),
            Some(path.clone()),
            "doc.md".into(),
            "on disk".into(),
            None,
            true,
        );
        assert!(!needs_recovery(&snap));
        snap.text = "unsaved edit".into();
        assert!(needs_recovery(&snap));
        fs::remove_file(&path).unwrap();
        assert!(needs_recovery(&snap));
    }

    #[test]
    fn corrupt_snapshot_files_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let store = RecoveryStore::new(dir.path().to_path_buf());
        fs::create_dir_all(dir.path()).unwrap();
        fs::write(dir.path().join("junk.json"), b"{not json").unwrap();
        assert!(store.list_snapshots().is_empty());
    }

    #[test]
    fn recovery_keys_are_stable() {
        let a = recovery_key(Some(Path::new("C:\\Docs\\Note.md")), 1);
        let b = recovery_key(Some(Path::new("c:/docs/note.md")), 2);
        assert_eq!(a, b);
        let u1 = recovery_key(None, 7);
        let u2 = recovery_key(None, 8);
        assert_ne!(u1, u2);
    }
}
