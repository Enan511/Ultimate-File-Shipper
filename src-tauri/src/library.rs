//! Folders the host keeps sharing. Videos inside them are found by scanning, so
//! receivers can browse them without the host adding every file.
use crate::files::{SharedItem, SourceStamp};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;
use walkdir::WalkDir;

pub const MAX_ROOTS: usize = 64;
pub const MAX_MOVIES: usize = 20_000;
const MAX_VISITED: usize = 500_000;
/// Receivers trigger a new scan once the last one is older than this.
pub const STALE_AFTER: Duration = Duration::from_secs(20);

#[derive(Clone, Debug)]
pub struct LibraryRoot {
    pub id: Uuid,
    pub path: PathBuf,
    pub available: bool,
    /// Folders chosen for the library are remembered. Those that are here because the
    /// host shared a folder with videos leave with that share.
    pub saved: bool,
}

#[derive(Clone, Debug)]
pub struct Movie {
    pub root: Uuid,
    /// Location below the library folder, with forward slashes.
    pub folder: String,
    pub modified: u64,
    /// `source_path` is the library folder, so opening rechecks every component below it.
    pub item: SharedItem,
}

#[derive(Default)]
pub struct Library {
    pub roots: Vec<LibraryRoot>,
    pub movies: Arc<HashMap<Uuid, Movie>>,
    /// Bumped when the visible contents change, so receivers only refetch then.
    pub version: u64,
    pub scanned: Option<Instant>,
    pub scanning: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RootView {
    pub id: Uuid,
    pub name: String,
    pub path: String,
    pub available: bool,
    pub saved: bool,
    pub movies: usize,
    pub size: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryView {
    pub roots: Vec<RootView>,
    pub scanning: bool,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    folders: Vec<PathBuf>,
}

/// Windows canonical paths carry a `\\?\` prefix that people should not see.
pub fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{share}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
    }
}

impl LibraryRoot {
    fn new(path: PathBuf, available: bool) -> Self {
        Self {
            id: stable_id(&path),
            path,
            available,
            saved: true,
        }
    }
    pub fn shared(path: PathBuf) -> Self {
        Self {
            saved: false,
            ..Self::new(path, true)
        }
    }
    pub fn inspect(path: &str) -> Result<Self> {
        let path = PathBuf::from(path.trim().trim_matches('"'));
        if !path.is_absolute() {
            anyhow::bail!("Use a complete, absolute folder path.");
        }
        let path = std::fs::canonicalize(&path)
            .with_context(|| format!("Cannot access {}", path.display()))?;
        if !path.is_dir() {
            anyhow::bail!("Choose a folder, not a file.");
        }
        Ok(Self::new(path, true))
    }
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| display_path(&self.path))
    }
}

impl Library {
    /// An unplugged drive keeps its place in the list, so nothing is dropped here.
    pub fn load(path: Option<&Path>) -> Self {
        let folders = path
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|data| serde_json::from_slice::<Saved>(&data).ok())
            .map(|saved| saved.folders)
            .unwrap_or_default();
        Self {
            roots: folders
                .into_iter()
                .filter(|path| path.is_absolute())
                .take(MAX_ROOTS)
                .map(|path| LibraryRoot::new(path, false))
                .collect(),
            ..Default::default()
        }
    }
    pub fn view(&self) -> LibraryView {
        let mut totals: HashMap<Uuid, (usize, u64)> = HashMap::new();
        for movie in self.movies.values() {
            let total = totals.entry(movie.root).or_default();
            total.0 += 1;
            total.1 += movie.item.size;
        }
        LibraryView {
            roots: self
                .roots
                .iter()
                .map(|root| {
                    let (movies, size) = totals.get(&root.id).copied().unwrap_or_default();
                    RootView {
                        id: root.id,
                        name: root.name(),
                        path: display_path(&root.path),
                        available: root.available,
                        saved: root.saved,
                        movies,
                        size,
                    }
                })
                .collect(),
            scanning: self.scanning,
        }
    }
}

pub fn save(path: &Path, roots: &[LibraryRoot]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let saved = Saved {
        folders: roots
            .iter()
            .filter(|root| root.saved)
            .map(|root| root.path.clone())
            .collect(),
    };
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, serde_json::to_vec_pretty(&saved)?)?;
    std::fs::rename(temp, path)?;
    Ok(())
}

/// The same file keeps its id across scans and restarts. Ids are not credentials.
fn stable_id(path: &Path) -> Uuid {
    let digest = Sha256::digest(path.as_os_str().as_encoded_bytes());
    let mut id = [0; 16];
    id.copy_from_slice(&digest[..16]);
    uuid::Builder::from_random_bytes(id).into_uuid()
}

/// The type to serve a video as, or nothing for any other file.
pub fn video_mime(path: &Path, size: u64) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "ogv" => "video/ogg",
        "avi" | "divx" => "video/x-msvideo",
        "wmv" => "video/x-ms-wmv",
        "flv" => "video/x-flv",
        "mpg" | "mpeg" | "vob" => "video/mpeg",
        "3gp" => "video/3gpp",
        "m2ts" => "video/mp2t",
        // Also the extensions of TypeScript sources, which are never this large.
        "ts" | "mts" if size >= 1_000_000 => "video/mp2t",
        _ => return None,
    })
}

pub struct Scan {
    pub available: HashMap<Uuid, bool>,
    pub movies: HashMap<Uuid, Movie>,
}

pub fn scan(roots: &[LibraryRoot]) -> Scan {
    let mut available = HashMap::new();
    let mut movies = HashMap::new();
    let mut seen = HashSet::new();
    let mut visited = 0;
    for root in roots {
        let reachable = SourceStamp::read(&root.path).is_ok_and(|stamp| stamp.is_directory);
        available.insert(root.id, reachable);
        if !reachable {
            continue;
        }
        // Unreadable folders, such as System Volume Information, are skipped.
        for entry in WalkDir::new(&root.path)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
        {
            visited += 1;
            if visited > MAX_VISITED || movies.len() >= MAX_MOVIES {
                return Scan { available, movies };
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let (path, size) = (entry.path(), metadata.len());
            let (Some(mime), Ok(modified)) = (video_mime(path, size), metadata.modified()) else {
                continue;
            };
            if size == 0 || !seen.insert(path.to_owned()) {
                continue;
            }
            let id = stable_id(path);
            let folder = path
                .parent()
                .and_then(|parent| parent.strip_prefix(&root.path).ok())
                .map(|folder| {
                    folder
                        .components()
                        .map(|part| part.as_os_str().to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/")
                })
                .unwrap_or_default();
            let modified_at = modified
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            movies.insert(
                id,
                Movie {
                    root: root.id,
                    folder,
                    modified: modified_at,
                    item: SharedItem {
                        id,
                        name: entry.file_name().to_string_lossy().into_owned(),
                        source_path: root.path.clone(),
                        size,
                        is_directory: false,
                        file_count: 1,
                        video_count: 1,
                        mime: mime.into(),
                        delete_after: false,
                        added_at: modified_at,
                        stamp: SourceStamp {
                            path: path.to_owned(),
                            size,
                            modified,
                            is_directory: false,
                        },
                    },
                },
            );
        }
    }
    Scan { available, movies }
}

/// Whether receivers would see a difference between two scans.
pub fn same(a: &HashMap<Uuid, Movie>, b: &HashMap<Uuid, Movie>) -> bool {
    a.len() == b.len()
        && a.iter().all(|(id, movie)| {
            b.get(id).is_some_and(|other| {
                other.item.size == movie.item.size
                    && other.item.stamp.modified == movie.item.stamp.modified
                    && other.root == movie.root
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_are_shown_without_the_windows_prefix() {
        assert_eq!(display_path(Path::new(r"\\?\D:\Movies")), r"D:\Movies");
        assert_eq!(display_path(Path::new(r"\\?\UNC\nas\tv")), r"\\nas\tv");
        assert_eq!(display_path(Path::new("/movies")), "/movies");
    }
    #[test]
    fn typescript_sources_are_not_movies() {
        assert!(video_mime(Path::new("server.ts"), 4_000).is_none());
        assert!(video_mime(Path::new("recording.ts"), 4_000_000).is_some());
        assert!(video_mime(Path::new("Film.MKV"), 10).is_some());
        assert!(video_mime(Path::new("notes.txt"), 10).is_none());
    }
}
