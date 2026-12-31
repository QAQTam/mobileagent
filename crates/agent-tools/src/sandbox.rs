//! Per-session sandboxed filesystem tools (ADR-0003).
//!
//! Enforces strict containment within `<app_data>/workspaces/<session_id>/`:
//! - Rejects absolute paths, Windows prefixes, NUL bytes, and `..` components.
//! - Canonicalizes existing paths (and deepest existing ancestors for writes)
//!   to block symlink escapes outside the sandbox root.

use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use crate::ToolError;

pub const DEFAULT_MAX_READ_BYTES: u64 = 256 * 1024;
pub const DEFAULT_MAX_WRITE_BYTES: usize = 1024 * 1024;
pub const DEFAULT_MAX_LIST_ENTRIES: usize = 200;
pub const DEFAULT_MAX_SEARCH_HITS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DirEntryInfo {
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchHit {
    pub path: String,
    pub line: usize,
    pub snippet: String,
}

#[derive(Debug, Clone)]
pub struct SandboxFs {
    root_canon: PathBuf,
    max_read_bytes: u64,
    max_write_bytes: usize,
}

impl SandboxFs {
    /// Binds a `SandboxFs` to `root`, creating it if necessary.
    pub fn new(root: impl AsRef<Path>) -> Result<Self, ToolError> {
        fs::create_dir_all(root.as_ref())?;
        let root_canon = fs::canonicalize(root.as_ref())?;
        Ok(Self {
            root_canon,
            max_read_bytes: DEFAULT_MAX_READ_BYTES,
            max_write_bytes: DEFAULT_MAX_WRITE_BYTES,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root_canon
    }

    pub fn read_text(&self, rel: &str) -> Result<String, ToolError> {
        let path = self.resolve_existing(rel)?;
        let meta = fs::metadata(&path)?;
        if meta.len() > self.max_read_bytes {
            return Err(ToolError::SizeLimitExceeded {
                actual: meta.len(),
                limit: self.max_read_bytes,
            });
        }
        Ok(fs::read_to_string(path)?)
    }

    pub fn write_text(&self, rel: &str, content: &str) -> Result<u64, ToolError> {
        if content.len() > self.max_write_bytes {
            return Err(ToolError::SizeLimitExceeded {
                actual: content.len() as u64,
                limit: self.max_write_bytes as u64,
            });
        }
        let target = self.resolve_for_write(rel)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
            let parent_canon = fs::canonicalize(parent)?;
            if !parent_canon.starts_with(&self.root_canon) {
                return Err(ToolError::SandboxEscape(rel.to_owned()));
            }
        }
        fs::write(&target, content)?;
        Ok(content.len() as u64)
    }

    pub fn edit_text(
        &self,
        rel: &str,
        target: &str,
        replacement: &str,
    ) -> Result<usize, ToolError> {
        if target.is_empty() {
            return Err(ToolError::EditFailed(
                "target string must not be empty".to_owned(),
            ));
        }
        let current = self.read_text(rel)?;
        let count = current.matches(target).count();
        if count == 0 {
            return Err(ToolError::EditFailed("target snippet not found".to_owned()));
        }
        if count > 1 {
            return Err(ToolError::EditFailed(format!(
                "target snippet matched {count} times; provide more context"
            )));
        }
        let updated = current.replacen(target, replacement, 1);
        self.write_text(rel, &updated)?;
        Ok(count)
    }

    pub fn list_dir(&self, rel: &str, max_entries: usize) -> Result<Vec<DirEntryInfo>, ToolError> {
        let dir = if rel.trim().is_empty() || rel.trim() == "." {
            self.root_canon.clone()
        } else {
            self.resolve_existing(rel)?
        };
        let cap = if max_entries == 0 {
            DEFAULT_MAX_LIST_ENTRIES
        } else {
            max_entries
        };
        let mut entries = Vec::new();
        for item in fs::read_dir(&dir)? {
            if entries.len() >= cap {
                break;
            }
            let item = item?;
            let meta = item.metadata()?;
            let rel_path = item
                .path()
                .strip_prefix(&self.root_canon)
                .unwrap_or(&item.path())
                .to_string_lossy()
                .replace('\\', "/");
            entries.push(DirEntryInfo {
                path: rel_path,
                is_dir: meta.is_dir(),
                size_bytes: meta.len(),
            });
        }
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(entries)
    }

    pub fn search_text(
        &self,
        query: &str,
        max_hits: usize,
        max_depth: usize,
    ) -> Result<Vec<SearchHit>, ToolError> {
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let needle = query.to_lowercase();
        let cap = if max_hits == 0 {
            DEFAULT_MAX_SEARCH_HITS
        } else {
            max_hits
        };
        let depth_cap = if max_depth == 0 { 8 } else { max_depth };
        let mut hits = Vec::new();
        self.walk_search(&self.root_canon, &needle, 0, depth_cap, cap, &mut hits)?;
        Ok(hits)
    }

    fn walk_search(
        &self,
        dir: &Path,
        needle: &str,
        depth: usize,
        max_depth: usize,
        max_hits: usize,
        hits: &mut Vec<SearchHit>,
    ) -> Result<(), ToolError> {
        if depth > max_depth || hits.len() >= max_hits {
            return Ok(());
        }
        let mut items: Vec<PathBuf> = fs::read_dir(dir)?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .collect();
        items.sort();

        for path in items {
            if hits.len() >= max_hits {
                break;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            // Skip symlinks during recursive search to avoid loops or escaping.
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                self.walk_search(&path, needle, depth + 1, max_depth, max_hits, hits)?;
            } else if meta.is_file() && meta.len() <= self.max_read_bytes {
                let Ok(content) = fs::read_to_string(&path) else {
                    continue;
                };
                let rel_path = path
                    .strip_prefix(&self.root_canon)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                for (idx, line) in content.lines().enumerate() {
                    if line.to_lowercase().contains(needle) {
                        let snippet: String = line.chars().take(200).collect();
                        hits.push(SearchHit {
                            path: rel_path.clone(),
                            line: idx + 1,
                            snippet,
                        });
                        if hits.len() >= max_hits {
                            break;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn validate_relative(&self, rel: &str) -> Result<PathBuf, ToolError> {
        if rel.contains('\0') {
            return Err(ToolError::InvalidPath("path contains NUL byte".to_owned()));
        }
        let trimmed = rel.trim();
        if trimmed.is_empty() {
            return Err(ToolError::InvalidPath("path is empty".to_owned()));
        }
        if trimmed.starts_with('/') || trimmed.starts_with('\\') {
            return Err(ToolError::SandboxEscape(rel.to_owned()));
        }
        let p = Path::new(trimmed);
        let mut clean = PathBuf::new();
        for comp in p.components() {
            match comp {
                Component::Normal(part) => clean.push(part),
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(ToolError::SandboxEscape(rel.to_owned()));
                }
            }
        }
        if clean.as_os_str().is_empty() {
            return Err(ToolError::InvalidPath("path resolves to empty".to_owned()));
        }
        Ok(clean)
    }

    fn resolve_existing(&self, rel: &str) -> Result<PathBuf, ToolError> {
        let clean = self.validate_relative(rel)?;
        let candidate = self.root_canon.join(clean);
        let canon = fs::canonicalize(&candidate)?;
        if !canon.starts_with(&self.root_canon) {
            return Err(ToolError::SandboxEscape(rel.to_owned()));
        }
        Ok(canon)
    }

    fn resolve_for_write(&self, rel: &str) -> Result<PathBuf, ToolError> {
        let clean = self.validate_relative(rel)?;
        let candidate = self.root_canon.join(&clean);
        if candidate.exists() {
            let canon = fs::canonicalize(&candidate)?;
            if !canon.starts_with(&self.root_canon) {
                return Err(ToolError::SandboxEscape(rel.to_owned()));
            }
            return Ok(canon);
        }

        // Canonicalize the deepest existing ancestor to catch symlinked parent directories.
        let mut ancestor = candidate.as_path();
        while !ancestor.exists() {
            match ancestor.parent() {
                Some(p) => ancestor = p,
                None => return Err(ToolError::SandboxEscape(rel.to_owned())),
            }
        }
        let ancestor_canon = fs::canonicalize(ancestor)?;
        if !ancestor_canon.starts_with(&self.root_canon) {
            return Err(ToolError::SandboxEscape(rel.to_owned()));
        }
        let suffix = candidate
            .strip_prefix(ancestor)
            .map_err(|_| ToolError::SandboxEscape(rel.to_owned()))?;
        Ok(ancestor_canon.join(suffix))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_write_edit_list_search_inside_sandbox() {
        let dir = tempfile::tempdir().unwrap();
        let fs_tool = SandboxFs::new(dir.path()).unwrap();

        fs_tool
            .write_text("notes/todo.md", "buy milk\ncall mom\n")
            .unwrap();
        assert_eq!(
            fs_tool.read_text("notes/todo.md").unwrap(),
            "buy milk\ncall mom\n"
        );

        fs_tool
            .edit_text("notes/todo.md", "milk", "coffee")
            .unwrap();
        assert!(
            fs_tool
                .read_text("notes/todo.md")
                .unwrap()
                .contains("coffee")
        );

        let list = fs_tool.list_dir("notes", 10).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].path, "notes/todo.md");

        let hits = fs_tool.search_text("COFFEE", 10, 4).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 1);
    }

    #[test]
    fn rejects_traversal_and_absolute_paths() {
        let dir = tempfile::tempdir().unwrap();
        let fs_tool = SandboxFs::new(dir.path()).unwrap();

        for bad in [
            "../secret.txt",
            "a/../../secret.txt",
            "/etc/passwd",
            "\\windows\\win.ini",
            "C:\\temp\\x",
        ] {
            assert!(
                matches!(
                    fs_tool.write_text(bad, "x"),
                    Err(ToolError::SandboxEscape(_))
                ),
                "expected escape rejection for {bad}"
            );
            assert!(
                matches!(fs_tool.read_text(bad), Err(ToolError::SandboxEscape(_))),
                "expected escape rejection for {bad}"
            );
        }
    }

    #[test]
    fn enforces_read_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        let mut fs_tool = SandboxFs::new(dir.path()).unwrap();
        fs_tool.write_text("big.txt", "0123456789abcdef").unwrap();
        fs_tool.max_read_bytes = 8;
        assert!(matches!(
            fs_tool.read_text("big.txt"),
            Err(ToolError::SizeLimitExceeded { .. })
        ));
    }
}
