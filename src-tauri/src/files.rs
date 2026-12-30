use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::fs::File;
use uuid::Uuid;
use walkdir::WalkDir;

pub const MAX_ENTRIES: usize = 100_000;

#[derive(Clone, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SharedItem {
    pub id: Uuid,
    pub name: String,
    pub source_path: PathBuf,
    pub size: u64,
    pub is_directory: bool,
    pub file_count: u64,
    /// Videos inside a shared folder. These can be browsed as well as downloaded in the ZIP.
    #[serde(skip)]
    pub video_count: u64,
    pub mime: String,
    pub delete_after: bool,
    pub added_at: u64,
    #[serde(skip)]
    pub stamp: SourceStamp,
}

#[derive(Clone, Debug)]
pub struct SourceStamp {
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
    pub is_directory: bool,
}

impl SourceStamp {
    pub fn read(path: &Path) -> Result<Self> {
        let metadata = std::fs::symlink_metadata(path)?;
        if metadata.file_type().is_symlink() {
            bail!("Symbolic links and junctions are not shared.");
        }
        if !metadata.is_file() && !metadata.is_dir() {
            bail!("Only regular files and directories can be shared.");
        }
        Ok(Self {
            path: path.to_owned(),
            size: metadata.len(),
            modified: metadata.modified()?,
            is_directory: metadata.is_dir(),
        })
    }
    pub fn unchanged(&self) -> bool {
        Self::read(&self.path).is_ok_and(|current| {
            current.size == self.size
                && current.modified == self.modified
                && current.is_directory == self.is_directory
        })
    }
    pub fn etag(&self) -> String {
        let modified = self
            .modified
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        format!("\"{:x}-{:x}\"", self.size, modified)
    }
}

#[derive(Clone)]
pub struct ArchiveEntry {
    pub name: String,
    pub stamp: SourceStamp,
}

pub fn inspect(path: PathBuf) -> Result<SharedItem> {
    if !path.is_absolute() {
        bail!("Use a complete, absolute file or folder path.");
    }
    // A user-selected root may resolve a shortcut, but descendants never follow links.
    let path = std::fs::canonicalize(&path)
        .with_context(|| format!("Cannot access {}", path.display()))?;
    let stamp = SourceStamp::read(&path)?;
    let name = path
        .file_name()
        .context("Sharing a whole drive is not supported. Choose a folder.")?
        .to_string_lossy()
        .into_owned();
    let mut item = SharedItem {
        id: Uuid::new_v4(),
        name,
        source_path: path,
        size: stamp.size,
        is_directory: stamp.is_directory,
        file_count: 1,
        video_count: 0,
        mime: if stamp.is_directory {
            "application/zip".into()
        } else {
            mime_guess::from_path(&stamp.path)
                .first_or_octet_stream()
                .to_string()
        },
        delete_after: false,
        added_at: crate::auth::unix_now(),
        stamp,
    };
    if item.is_directory {
        let entries = archive_entries(std::slice::from_ref(&item))?;
        item.size =
            entries
                .iter()
                .filter(|e| !e.stamp.is_directory)
                .try_fold(0_u64, |sum, e| {
                    sum.checked_add(e.stamp.size)
                        .context("Folder size overflow")
                })?;
        item.file_count = entries.iter().filter(|e| !e.stamp.is_directory).count() as u64;
        item.video_count = entries
            .iter()
            .filter(|e| {
                !e.stamp.is_directory
                    && crate::library::video_mime(&e.stamp.path, e.stamp.size).is_some()
            })
            .count() as u64;
    }
    Ok(item)
}

pub fn safe_name(value: &str) -> String {
    let name: String = value
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '"' | '<' | '>' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim_matches(['.', ' ']);
    if name.is_empty() {
        "shared-file".into()
    } else {
        name.to_owned()
    }
}

/// The manifest contains metadata only. File contents are always read in bounded chunks.
pub fn archive_entries(items: &[SharedItem]) -> Result<Vec<ArchiveEntry>> {
    let mut entries = Vec::new();
    let mut metadata_bytes = 0_usize;
    let mut used = std::collections::HashSet::new();
    for item in items {
        let mut base = safe_name(&item.name);
        if !used.insert(base.clone()) {
            base = format!("{}-{}", &item.id.to_string()[..8], base);
            used.insert(base.clone());
        }
        if item.is_directory {
            for result in WalkDir::new(&item.source_path)
                .follow_links(false)
                .sort_by_file_name()
            {
                let entry = result.context("Cannot read a shared directory")?;
                if entry.file_type().is_symlink() {
                    continue;
                }
                let stamp = SourceStamp::read(entry.path())?;
                let relative = entry.path().strip_prefix(&item.source_path)?;
                let relative = relative
                    .components()
                    .map(|p| safe_name(&p.as_os_str().to_string_lossy()))
                    .collect::<Vec<_>>()
                    .join("/");
                let mut name = if relative.is_empty() {
                    base.clone()
                } else {
                    format!("{base}/{relative}")
                };
                if stamp.is_directory {
                    name.push('/');
                }
                metadata_bytes += name.len() + stamp.path.as_os_str().len() * 2 + 64;
                if metadata_bytes > 32 * 1024 * 1024 {
                    bail!(
                        "Archive metadata exceeds the 32 MiB safety limit. Share smaller folders."
                    );
                }
                entries.push(ArchiveEntry { name, stamp });
                if entries.len() > MAX_ENTRIES {
                    bail!("Archive exceeds the 100,000-entry safety limit. Share smaller folders.");
                }
            }
        } else {
            if !item.stamp.unchanged() {
                bail!("A source changed. Remove it and add it again.");
            }
            entries.push(ArchiveEntry {
                name: base,
                stamp: item.stamp.clone(),
            });
            metadata_bytes += item.name.len() + item.source_path.as_os_str().len() * 2 + 64;
        }
        if entries.len() > MAX_ENTRIES || metadata_bytes > 32 * 1024 * 1024 {
            bail!("Archive exceeds its entry or metadata safety limit.");
        }
    }
    Ok(entries)
}

/// Recheck each component before opening. An HTTP caller can select an opaque ID,
/// never a filesystem path. Reject symlink replacements under shared roots.
pub async fn open_checked(stamp: &SourceStamp, root: &Path) -> Result<File> {
    let relative = stamp
        .path
        .strip_prefix(root)
        .context("Source escaped its shared root")?;
    let mut current = root.to_path_buf();
    if tokio::fs::symlink_metadata(&current)
        .await?
        .file_type()
        .is_symlink()
    {
        bail!("Shared root was replaced by a link");
    }
    for component in relative.components() {
        current.push(component);
        if tokio::fs::symlink_metadata(&current)
            .await?
            .file_type()
            .is_symlink()
        {
            bail!("Source was replaced by a link");
        }
    }
    let file = File::open(&stamp.path).await?;
    let metadata = file.metadata().await?;
    if !metadata.is_file() || metadata.len() != stamp.size || metadata.modified()? != stamp.modified
    {
        bail!("Source changed. Remove it and add it again.");
    }
    Ok(file)
}

/// Called only following a full transfer AND an authenticated receiver receipt.
/// Never use recursive removal: changed files and new descendants must survive.
pub fn delete_confirmed(item: &SharedItem, sources: &[SourceStamp]) -> Result<()> {
    let sources: Vec<_> = sources
        .iter()
        .filter(|s| s.path == item.source_path || s.path.starts_with(&item.source_path))
        .collect();
    if sources.is_empty() {
        bail!("No download receipt for this source");
    }
    for source in &sources {
        if !source.is_directory && !source.unchanged() {
            bail!("Source changed; nothing was deleted.");
        }
        let canonical = std::fs::canonicalize(&source.path)?;
        if canonical != source.path {
            bail!("Source was replaced; nothing was deleted.");
        }
    }
    for source in sources.iter().filter(|s| !s.is_directory) {
        std::fs::remove_file(&source.path)?;
    }
    let mut directories: Vec<_> = sources.iter().filter(|s| s.is_directory).collect();
    directories.sort_by_key(|s| std::cmp::Reverse(s.path.components().count()));
    for source in directories {
        std::fs::remove_dir(&source.path)
            .context("New or changed files were preserved in the source folder")?;
    }
    Ok(())
}
