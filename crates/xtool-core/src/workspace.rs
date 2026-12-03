//! Managed workspace storage under `<data_dir>/workspaces/<tool>/<id>/`.
//!
//! Keeps uploaded files, project state, and exported artifacts isolated inside
//! the configured data directory with safe filename sanitization.

use std::path::{Component, Path, PathBuf};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum WorkspaceError {
    #[error("invalid path component: {0}")]
    InvalidPath(String),
    #[error("workspace IO error at {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

#[derive(Debug, Clone)]
pub struct WorkspaceManager {
    root: PathBuf,
}

impl WorkspaceManager {
    pub fn new(data_dir: &Path) -> Result<Self, WorkspaceError> {
        let root = data_dir.join("workspaces");
        std::fs::create_dir_all(&root).map_err(|source| WorkspaceError::Io {
            path: root.clone(),
            source,
        })?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Return `<root>/<tool>`, creating it if absent.
    pub fn tool_dir(&self, tool: &str) -> Result<PathBuf, WorkspaceError> {
        let safe_tool = sanitize_segment(tool)?;
        let dir = self.root.join(safe_tool);
        std::fs::create_dir_all(&dir).map_err(|source| WorkspaceError::Io {
            path: dir.clone(),
            source,
        })?;
        Ok(dir)
    }

    /// Return `<root>/<tool>/<item_id>`, creating it if absent.
    pub fn item_dir(&self, tool: &str, item_id: &str) -> Result<PathBuf, WorkspaceError> {
        let safe_id = sanitize_segment(item_id)?;
        let dir = self.tool_dir(tool)?.join(safe_id);
        std::fs::create_dir_all(&dir).map_err(|source| WorkspaceError::Io {
            path: dir.clone(),
            source,
        })?;
        Ok(dir)
    }

    /// Resolve a safe relative subpath inside an item directory.
    pub fn resolve_inside(base: &Path, rel: &str) -> Result<PathBuf, WorkspaceError> {
        let trimmed = rel.trim().replace('\\', "/");
        if trimmed.is_empty() {
            return Err(WorkspaceError::InvalidPath("empty relative path".into()));
        }
        let mut out = base.to_path_buf();
        let mut pushed = false;
        for comp in Path::new(&trimmed).components() {
            match comp {
                Component::Normal(seg) => {
                    let s = seg.to_string_lossy();
                    if s.is_empty() || s == "." || s == ".." {
                        return Err(WorkspaceError::InvalidPath(rel.to_string()));
                    }
                    out.push(seg);
                    pushed = true;
                }
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(WorkspaceError::InvalidPath(rel.to_string()));
                }
            }
        }
        if !pushed {
            return Err(WorkspaceError::InvalidPath(rel.to_string()));
        }
        Ok(out)
    }

    /// Sanitize a single uploaded filename while preserving its extension.
    pub fn sanitize_filename(name: &str) -> String {
        let base = Path::new(name)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".to_string());
        let cleaned: String = base
            .chars()
            .map(|c| match c {
                '/' | '\\' | '\0' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
                c if c.is_control() => '_',
                c => c,
            })
            .collect();
        let trimmed = cleaned.trim().trim_matches('.');
        if trimmed.is_empty() {
            "file".to_string()
        } else {
            trimmed.to_string()
        }
    }

    /// Remove an entire item directory if present.
    pub fn remove_item(&self, tool: &str, item_id: &str) -> Result<(), WorkspaceError> {
        let safe_tool = sanitize_segment(tool)?;
        let safe_id = sanitize_segment(item_id)?;
        let dir = self.root.join(safe_tool).join(safe_id);
        if dir.exists() {
            std::fs::remove_dir_all(&dir)
                .map_err(|source| WorkspaceError::Io { path: dir, source })?;
        }
        Ok(())
    }
}

fn sanitize_segment(seg: &str) -> Result<&str, WorkspaceError> {
    let s = seg.trim();
    if s.is_empty()
        || s == "."
        || s == ".."
        || s.contains('/')
        || s.contains('\\')
        || s.contains('\0')
    {
        return Err(WorkspaceError::InvalidPath(seg.to_string()));
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let ws = WorkspaceManager::new(dir.path()).unwrap();
        let item = ws.item_dir("translate", "proj-1").unwrap();
        assert!(WorkspaceManager::resolve_inside(&item, "../escape.txt").is_err());
        assert!(WorkspaceManager::resolve_inside(&item, "/etc/passwd").is_err());
        let ok = WorkspaceManager::resolve_inside(&item, "sub/ch1.txt").unwrap();
        assert!(ok.starts_with(&item));
    }

    #[test]
    fn sanitizes_filenames() {
        assert_eq!(
            WorkspaceManager::sanitize_filename("../../evil:name?.srt"),
            "evil_name_.srt"
        );
        assert_eq!(WorkspaceManager::sanitize_filename("..."), "file");
    }
}
