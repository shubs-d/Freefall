//! Per-app Markdown notes stored in `<data_dir>/notes/<sanitized_app>.md` (Section 4.9 & R7).
//!
//! Loaded into the agent's context whenever that application is frontmost, and viewable,
//! editable, or deletable by the user via CLI (`freefall notes`) or Desktop UI.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum NotesError {
    #[error("empty or invalid application identifier")]
    InvalidAppName,
    #[error("notes I/O error on {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppNoteEntry {
    pub app: String,
    pub path: PathBuf,
    pub content: String,
}

/// Sanitize an arbitrary window class / executable name into a safe lowercase file stem
/// (strictly `[a-z0-9_-]`, preventing any path traversal).
pub fn sanitize_app_slug(app: &str) -> Option<String> {
    let mut slug = String::with_capacity(app.len().min(64));
    let mut prev_sep = false;
    for ch in app.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if matches!(ch, '-' | '_' | '.' | ' ' | '/' | '\\') && !slug.is_empty() && !prev_sep
        {
            slug.push('-');
            prev_sep = true;
        }
        if slug.len() >= 64 {
            break;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    (!slug.is_empty()).then_some(slug)
}

#[derive(Debug, Clone)]
pub struct AppNotesStore {
    dir: PathBuf,
}

impl AppNotesStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn path_for(&self, app: &str) -> Result<PathBuf, NotesError> {
        let slug = sanitize_app_slug(app).ok_or(NotesError::InvalidAppName)?;
        Ok(self.dir.join(format!("{slug}.md")))
    }

    pub fn load(&self, app: &str) -> Result<Option<String>, NotesError> {
        let path = self.path_for(app)?;
        match fs::read_to_string(&path) {
            Ok(s) => Ok(Some(s)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(NotesError::Io { path, source }),
        }
    }

    pub fn save(&self, app: &str, markdown: &str) -> Result<PathBuf, NotesError> {
        let path = self.path_for(app)?;
        fs::create_dir_all(&self.dir).map_err(|source| NotesError::Io {
            path: self.dir.clone(),
            source,
        })?;
        fs::write(&path, markdown).map_err(|source| NotesError::Io {
            path: path.clone(),
            source,
        })?;
        Ok(path)
    }

    /// Append a concise bullet note for `app` (capped at 4 KiB per app so model context stays lean).
    pub fn append_bullet(&self, app: &str, bullet: &str) -> Result<PathBuf, NotesError> {
        let clean_bullet = bullet.trim().replace('\n', " ");
        let existing = self.load(app)?.unwrap_or_else(|| format!("# {app}\n\n"));
        let mut combined = existing;
        if !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str("- ");
        combined.push_str(&clean_bullet);
        combined.push('\n');
        if combined.len() > 4096 {
            combined.truncate(4096);
        }
        self.save(app, &combined)
    }

    pub fn delete(&self, app: &str) -> Result<bool, NotesError> {
        let path = self.path_for(app)?;
        match fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(source) => Err(NotesError::Io { path, source }),
        }
    }

    pub fn list(&self) -> Result<Vec<AppNoteEntry>, NotesError> {
        let rd = match fs::read_dir(&self.dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => {
                return Err(NotesError::Io {
                    path: self.dir.clone(),
                    source,
                });
            }
        };
        let mut entries = Vec::new();
        for item in rd {
            let item = item.map_err(|source| NotesError::Io {
                path: self.dir.clone(),
                source,
            })?;
            let path = item.path();
            if path.extension().and_then(|s| s.to_str()) != Some("md") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let content = fs::read_to_string(&path).map_err(|source| NotesError::Io {
                path: path.clone(),
                source,
            })?;
            entries.push(AppNoteEntry {
                app: stem.to_owned(),
                path,
                content,
            });
        }
        entries.sort_by(|a, b| a.app.cmp(&b.app));
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn sanitizes_traversal_and_supports_crud() {
        assert_eq!(
            sanitize_app_slug("../../etc/passwd"),
            Some("etc-passwd".into())
        );
        assert_eq!(
            sanitize_app_slug("org.mozilla.firefox"),
            Some("org-mozilla-firefox".into())
        );
        assert_eq!(sanitize_app_slug("   "), None);

        let tmp = TempDir::new().expect("tempdir");
        let store = AppNotesStore::new(tmp.path().join("notes"));
        assert!(store.list().expect("list").is_empty());

        store
            .append_bullet("GIMP", "Press Shift+C to activate the Crop tool.")
            .expect("append");
        let loaded = store.load("gimp").expect("load").expect("present");
        assert!(loaded.contains("Shift+C"));
        assert_eq!(store.list().expect("list").len(), 1);

        assert!(store.delete("gimp").expect("delete"));
        assert!(store.load("gimp").expect("load after delete").is_none());
    }
}
