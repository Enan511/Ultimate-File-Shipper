use crate::{
    auth::{self, Security},
    files::{self, SharedItem, SourceStamp},
    library::{self, Library, LibraryRoot, LibraryView},
};
use anyhow::{bail, Context, Result};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    net::Ipv4Addr,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering},
        Arc, Mutex as StdMutex,
    },
    time::{Duration, Instant},
};
use tokio::sync::{broadcast, Mutex, RwLock, Semaphore};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum NetworkMode {
    #[default]
    Lan,
    Global,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub port: u16,
    pub interface_ip: Option<Ipv4Addr>,
    pub mode: NetworkMode,
    pub pin: String,
    pub auto_stop: bool,
    pub expires_minutes: Option<u64>,
    pub bandwidth_mbps: Option<u64>,
    pub minimize_to_tray: bool,
    pub notifications: bool,
    pub sound: bool,
    pub clipboard_watch: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            port: 8080,
            interface_ip: None,
            mode: NetworkMode::Lan,
            pin: String::new(),
            auto_stop: false,
            expires_minutes: None,
            bandwidth_mbps: None,
            minimize_to_tray: true,
            notifications: true,
            sound: true,
            clipboard_watch: false,
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<()> {
        if self.port == 0 {
            bail!("Choose a port between 1 and 65535.");
        }
        if !self.pin.is_empty() && !auth::valid_pin(&self.pin) {
            bail!("Use a 4–6 digit PIN or a password with 8–128 characters.");
        }
        if self
            .expires_minutes
            .is_some_and(|m| ![15, 30, 60].contains(&m))
        {
            bail!("Choose 15, 30, 60 minutes, or never.");
        }
        if self.bandwidth_mbps.is_some_and(|n| n == 0 || n > 1000) {
            bail!("Bandwidth must be 1–1000 MB/s or unlimited.");
        }
        Ok(())
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkInterface {
    pub name: String,
    pub ip: Ipv4Addr,
}

pub fn interfaces() -> Vec<NetworkInterface> {
    let mut entries: Vec<_> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|entry| {
            let std::net::IpAddr::V4(ip) = entry.ip() else {
                return None;
            };
            if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || ip.is_multicast() {
                return None;
            }
            Some(NetworkInterface {
                name: entry.name,
                ip,
            })
        })
        .collect();
    // Prefer the interface selected by the OS routing table, then RFC1918 adapters.
    let routed = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .ok()
        .and_then(|socket| {
            socket.connect((Ipv4Addr::new(1, 1, 1, 1), 53)).ok()?;
            match socket.local_addr().ok()?.ip() {
                std::net::IpAddr::V4(ip) => Some(ip),
                _ => None,
            }
        });
    entries.sort_by_key(|entry| {
        (
            Some(entry.ip) != routed,
            !entry.ip.is_private(),
            entry.name.clone(),
        )
    });
    entries.dedup_by_key(|entry| entry.ip);
    entries
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub online: bool,
    pub port: u16,
    pub url: Option<String>,
    pub pin: String,
    pub tunnel_status: String,
    pub last_error: Option<String>,
}

pub struct ClientLimiter {
    cap: AtomicU64,
    next: Mutex<Instant>,
}
impl ClientLimiter {
    pub fn new(mbps: Option<u64>) -> Self {
        Self {
            cap: AtomicU64::new(mbps.unwrap_or(0) * 1_000_000),
            next: Mutex::new(Instant::now()),
        }
    }
    pub fn set(&self, mbps: Option<u64>) {
        self.cap
            .store(mbps.unwrap_or(0) * 1_000_000, Ordering::Relaxed);
    }
    pub async fn wait(&self, bytes: usize, cancel: &CancellationToken) -> std::io::Result<()> {
        let cap = self.cap.load(Ordering::Relaxed);
        if cap == 0 {
            return Ok(());
        }
        let at = {
            let mut next = self.next.lock().await;
            let at = (*next).max(Instant::now());
            *next = at + Duration::from_secs_f64(bytes as f64 / cap as f64);
            at
        };
        tokio::select! {
            _ = cancel.cancelled() => Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "Session stopped")),
            _ = tokio::time::sleep_until(at.into()) => Ok(())
        }
    }
}

#[derive(Clone)]
pub struct Peer {
    pub id: Uuid,
    pub ip: String,
    pub device: String,
    pub last_seen: Instant,
    pub expires: u64,
    /// Media-player links keep working until then, even once the page signs out by age.
    pub links_until: u64,
    pub limiter: Arc<ClientLimiter>,
    pub slots: Arc<Semaphore>,
}

impl Peer {
    pub fn alive(&self) -> bool {
        self.expires.max(self.links_until) > auth::unix_now()
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerView {
    pub id: Uuid,
    pub ip: String,
    pub device: String,
    pub active_transfers: usize,
}

#[derive(Clone)]
pub struct Coverage {
    pub item: Uuid,
    pub start: u64,
    pub end: u64,
    pub length: u64,
    pub etag: String,
}

/// How long an interrupted delivery stays active while a browser hands it to its
/// download manager or opens the next range request.
const HANDOFF_GRACE: Duration = Duration::from_secs(3);
const MAX_SEGMENTS: usize = 1024;

/// Requests and bytes belonging to one delivery. Browsers may split a single tap
/// into several range requests, or abandon a probe and start again.
#[derive(Default)]
struct Delivery {
    live: usize,
    /// Bumped by every joining request, so a pending grace timer can tell it is stale.
    epoch: u64,
    /// Bumped when a request restarts from the beginning. Older streams stop counting.
    generation: u64,
    /// Sorted, disjoint `[start, end)` file offsets handed to the transport.
    segments: Vec<(u64, u64)>,
    archive_done: bool,
    failed: bool,
}

impl Delivery {
    fn cover(&mut self, start: u64, end: u64) -> u64 {
        if self.segments.len() < MAX_SEGMENTS {
            self.segments.push((start, end));
            self.segments.sort_unstable();
            let mut merged: Vec<(u64, u64)> = Vec::with_capacity(self.segments.len());
            for &(start, end) in &self.segments {
                match merged.last_mut() {
                    Some(last) if start <= last.1 => last.1 = last.1.max(end),
                    _ => merged.push((start, end)),
                }
            }
            self.segments = merged;
        }
        self.segments.iter().map(|(start, end)| end - start).sum()
    }
}

pub struct Transfer {
    pub id: Uuid,
    /// Receiver-generated id shared by every request from one tap.
    pub request: Option<Uuid>,
    pub peer_id: Uuid,
    pub item_ids: Vec<Uuid>,
    pub name: String,
    pub device: String,
    pub ip: String,
    pub preview: bool,
    pub total: Option<u64>,
    pub bytes: AtomicU64,
    pub status: AtomicU8, // active, completed, cancelled, failed
    pub started_at: u64,
    pub started: Instant,
    pub cancel: CancellationToken,
    pub sources: StdMutex<Vec<SourceStamp>>,
    pub coverage: Vec<Coverage>,
    pub archive: bool,
    pub eligible: StdMutex<Vec<Uuid>>,
    pub confirmed: AtomicBool,
    pub note: StdMutex<Option<String>>,
    samples: StdMutex<VecDeque<(Instant, u64)>>,
    delivery: StdMutex<Delivery>,
    announced: AtomicBool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferView {
    pub id: Uuid,
    pub name: String,
    pub device: String,
    pub ip: String,
    pub preview: bool,
    pub total: Option<u64>,
    pub bytes: u64,
    pub status: String,
    pub started_at: u64,
    pub speed_bps: f64,
    pub eta_seconds: Option<u64>,
    pub requires_confirmation: bool,
    pub confirmed: bool,
    pub note: Option<String>,
}

pub struct TransferPlan {
    pub request: Option<Uuid>,
    pub name: String,
    pub total: Option<u64>,
    pub preview: bool,
    pub sources: Vec<SourceStamp>,
    pub coverage: Vec<Coverage>,
    pub archive: bool,
}

impl Transfer {
    pub fn new(
        peer: &Peer,
        items: &[SharedItem],
        plan: TransferPlan,
        session_cancel: &CancellationToken,
    ) -> Self {
        let TransferPlan {
            request,
            name,
            total,
            preview,
            sources,
            coverage,
            archive,
        } = plan;
        Self {
            id: Uuid::new_v4(),
            request,
            peer_id: peer.id,
            item_ids: items.iter().map(|item| item.id).collect(),
            name,
            device: peer.device.clone(),
            ip: peer.ip.clone(),
            preview,
            total,
            bytes: AtomicU64::new(0),
            status: AtomicU8::new(0),
            started_at: auth::unix_now(),
            started: Instant::now(),
            cancel: session_cancel.child_token(),
            sources: StdMutex::new(sources),
            coverage,
            archive,
            eligible: StdMutex::new(Vec::new()),
            confirmed: AtomicBool::new(false),
            note: StdMutex::new(None),
            samples: StdMutex::new(VecDeque::from([(Instant::now(), 0)])),
            delivery: StdMutex::new(Delivery::default()),
            announced: AtomicBool::new(false),
        }
    }
    fn live(&self) -> usize {
        self.delivery.lock().expect("delivery lock").live
    }
    /// Whether another request from the same tap continues this delivery.
    fn accepts(&self, other: &Transfer) -> bool {
        self.request.is_some()
            && self.request == other.request
            && self.peer_id == other.peer_id
            && self.archive == other.archive
            && self.preview == other.preview
            && self.item_ids == other.item_ids
            && self.total == other.total
            && self.coverage.first().map(|c| &c.etag) == other.coverage.first().map(|c| &c.etag)
            && !self.cancel.is_cancelled()
            && !self.confirmed.load(Ordering::Acquire)
    }
    fn join(&self, restart: bool) -> u64 {
        let mut delivery = self.delivery.lock().expect("delivery lock");
        delivery.live += 1;
        delivery.epoch += 1;
        delivery.failed = false;
        if restart {
            delivery.generation += 1;
            delivery.segments.clear();
            delivery.archive_done = false;
            self.bytes.store(0, Ordering::Relaxed);
            *self.samples.lock().expect("sample lock") = VecDeque::from([(Instant::now(), 0)]);
        }
        delivery.generation
    }
    /// Records file bytes for a grouped delivery. Overlapping requests count once.
    pub fn cover(&self, generation: u64, start: u64, length: u64) {
        let mut delivery = self.delivery.lock().expect("delivery lock");
        if delivery.generation == generation {
            let bytes = delivery.cover(start, start + length);
            self.bytes.store(bytes, Ordering::Relaxed);
        }
    }
    /// Records streamed bytes that have no file offset, unless a restart replaced them.
    pub fn count(&self, generation: u64, bytes: u64) {
        let delivery = self.delivery.lock().expect("delivery lock");
        if delivery.generation == generation {
            self.bytes.fetch_add(bytes, Ordering::Relaxed);
        }
    }
    pub fn view(&self) -> TransferView {
        let bytes = self.bytes.load(Ordering::Relaxed);
        let status = self.status.load(Ordering::Acquire);
        let now = Instant::now();
        let speed = if status == 0 {
            let mut samples = self.samples.lock().expect("sample lock");
            if samples
                .back()
                .is_none_or(|(at, _)| now.duration_since(*at) > Duration::from_millis(200))
            {
                samples.push_back((now, bytes));
            }
            while samples.len() > 1 && now.duration_since(samples[0].0) > Duration::from_secs(5) {
                samples.pop_front();
            }
            let (at, before) = samples.front().copied().unwrap_or((self.started, 0));
            if now.duration_since(at).as_secs_f64() > 0.1 {
                bytes.saturating_sub(before) as f64 / now.duration_since(at).as_secs_f64()
            } else {
                0.0
            }
        } else {
            0.0
        };
        TransferView {
            id: self.id,
            name: self.name.clone(),
            device: self.device.clone(),
            ip: self.ip.clone(),
            preview: self.preview,
            total: self.total,
            bytes,
            status: ["active", "completed", "cancelled", "failed"]
                .get(status as usize)
                .unwrap_or(&"failed")
                .to_string(),
            started_at: self.started_at,
            speed_bps: speed,
            eta_seconds: self.total.and_then(|total| {
                (speed > 0.0).then(|| (total.saturating_sub(bytes) as f64 / speed).ceil() as u64)
            }),
            requires_confirmation: !self.eligible.lock().expect("receipt lock").is_empty()
                && !self.confirmed.load(Ordering::Acquire),
            confirmed: self.confirmed.load(Ordering::Acquire),
            note: self.note.lock().expect("note lock").clone(),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AppEvent {
    TransferCompleted { name: String, device: String },
    ClipboardPaths { paths: Vec<String> },
    Notice { message: String },
}

pub struct AppState {
    pub settings: Settings,
    pub server: ServerInfo,
    pub items: Vec<SharedItem>,
    pub library: Library,
    pub security: Option<Security>,
    pub peers: HashMap<Uuid, Peer>,
    pub transfers: VecDeque<Arc<Transfer>>,
    pub deleting: HashSet<Uuid>,
    pub coverage: HashMap<(Uuid, Uuid, String), Vec<(u64, u64)>>,
    pub started: Option<Instant>,
    pub session_cancel: CancellationToken,
}

impl AppState {
    /// Finds a manually shared item or a library movie by its opaque id.
    pub fn item(&self, id: Uuid) -> Option<&SharedItem> {
        self.items
            .iter()
            .find(|item| item.id == id && !self.deleting.contains(&id))
            .or_else(|| self.library.movies.get(&id).map(|movie| &movie.item))
    }
}

pub struct ServerControl {
    pub cancel: CancellationToken,
    pub task: tokio::task::JoinHandle<()>,
    pub tunnel: Option<crate::tunnel::Tunnel>,
}

#[derive(Clone)]
pub struct Manager {
    pub state: Arc<RwLock<AppState>>,
    pub bytes: Arc<AtomicU64>,
    pub events: broadcast::Sender<AppEvent>,
    pub control: Arc<Mutex<Option<ServerControl>>>,
    pub lifecycle: Arc<Mutex<()>>,
    pub archive_slots: Arc<Semaphore>,
    bandwidth: Arc<StdMutex<VecDeque<(Instant, u64)>>>,
    settings_path: Option<PathBuf>,
    library_path: Option<PathBuf>,
    library_scan: Arc<Mutex<()>>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub settings: Settings,
    pub server: ServerInfo,
    pub items: Vec<SharedItem>,
    pub library: LibraryView,
    pub interfaces: Vec<NetworkInterface>,
    pub peers: Vec<PeerView>,
    pub transfers: Vec<TransferView>,
    pub total_bytes: u64,
    pub bandwidth_bps: f64,
    pub uptime_seconds: u64,
}

impl Manager {
    pub fn new(settings_path: Option<PathBuf>) -> Self {
        let settings = settings_path
            .as_ref()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|data| serde_json::from_slice::<Settings>(&data).ok())
            .filter(|settings| settings.validate().is_ok())
            .unwrap_or_default();
        let library_path = settings_path
            .as_ref()
            .map(|path| path.with_file_name("library.json"));
        let (events, _) = broadcast::channel(128);
        Self {
            state: Arc::new(RwLock::new(AppState {
                settings,
                server: ServerInfo::default(),
                items: Vec::new(),
                library: Library::load(library_path.as_deref()),
                security: None,
                peers: HashMap::new(),
                transfers: VecDeque::new(),
                deleting: HashSet::new(),
                coverage: HashMap::new(),
                started: None,
                session_cancel: CancellationToken::new(),
            })),
            bytes: Arc::new(AtomicU64::new(0)),
            events,
            control: Arc::new(Mutex::new(None)),
            lifecycle: Arc::new(Mutex::new(())),
            archive_slots: Arc::new(Semaphore::new(2)),
            bandwidth: Arc::new(StdMutex::new(VecDeque::from([(Instant::now(), 0)]))),
            settings_path,
            library_path,
            library_scan: Arc::new(Mutex::new(())),
        }
    }

    pub async fn snapshot(&self) -> Snapshot {
        let total_bytes = self.bytes.load(Ordering::Relaxed);
        let bandwidth_bps = {
            let now = Instant::now();
            let mut samples = self.bandwidth.lock().expect("bandwidth lock");
            if samples
                .back()
                .is_none_or(|(at, _)| now.duration_since(*at) >= Duration::from_millis(200))
            {
                samples.push_back((now, total_bytes));
            }
            while samples.len() > 2 && now.duration_since(samples[1].0) > Duration::from_secs(5) {
                samples.pop_front();
            }
            let (at, before) = samples.front().copied().unwrap_or((now, 0));
            if now.duration_since(at).as_secs_f64() >= 0.1 {
                total_bytes.saturating_sub(before) as f64 / now.duration_since(at).as_secs_f64()
            } else {
                0.0
            }
        };
        let interfaces = interfaces();
        let state = self.state.read().await;
        let transfers: Vec<_> = state
            .transfers
            .iter()
            .map(|transfer| transfer.view())
            .collect();
        let peers = state
            .peers
            .values()
            .filter(|peer| {
                peer.last_seen.elapsed() < Duration::from_secs(30)
                    || state.transfers.iter().any(|transfer| {
                        transfer.peer_id == peer.id && transfer.status.load(Ordering::Acquire) == 0
                    })
            })
            .map(|peer| PeerView {
                id: peer.id,
                ip: peer.ip.clone(),
                device: peer.device.clone(),
                active_transfers: state
                    .transfers
                    .iter()
                    .filter(|t| t.peer_id == peer.id && t.status.load(Ordering::Acquire) == 0)
                    .count(),
            })
            .collect();
        Snapshot {
            settings: state.settings.clone(),
            server: state.server.clone(),
            items: state.items.clone(),
            library: state.library.view(),
            interfaces,
            peers,
            total_bytes,
            bandwidth_bps,
            transfers,
            uptime_seconds: state.started.map(|at| at.elapsed().as_secs()).unwrap_or(0),
        }
    }

    pub async fn update_settings(&self, settings: Settings) -> Result<()> {
        settings.validate()?;
        let mut state = self.state.write().await;
        if state.server.online
            && (settings.port != state.settings.port
                || settings.interface_ip != state.settings.interface_ip
                || settings.mode != state.settings.mode
                || settings.pin != state.settings.pin
                || settings.expires_minutes != state.settings.expires_minutes)
        {
            bail!("Stop the server before changing network, PIN, or expiry settings.");
        }
        if let Some(path) = &self.settings_path {
            let mut persisted = settings.clone();
            persisted.pin.clear(); // Never persist a session credential.
            if let Some(parent) = path.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            let temp = path.with_extension("json.tmp");
            tokio::fs::write(&temp, serde_json::to_vec_pretty(&persisted)?).await?;
            tokio::fs::rename(temp, path).await?;
        }
        for peer in state.peers.values() {
            peer.limiter.set(settings.bandwidth_mbps);
        }
        state.settings = settings;
        Ok(())
    }

    pub async fn add_paths(&self, paths: Vec<String>) -> Result<Vec<SharedItem>> {
        if paths.is_empty() || paths.len() > 256 {
            bail!("Add between 1 and 256 paths at a time.");
        }
        let inspected = tokio::task::spawn_blocking(move || {
            paths
                .into_iter()
                .map(|path| files::inspect(PathBuf::from(path.trim().trim_matches('"'))))
                .collect::<Result<Vec<_>>>()
        })
        .await??;
        let mut state = self.state.write().await;
        if state.items.len() + inspected.len() > 1024 {
            bail!("The session can share up to 1,024 roots.");
        }
        let mut added = Vec::new();
        for item in inspected {
            if !state
                .items
                .iter()
                .any(|old| old.source_path == item.source_path)
            {
                state.items.push(item.clone());
                added.push(item);
            }
        }
        // A shared folder with videos can be opened by receivers, not only downloaded whole.
        let mut browsable = false;
        for item in added.iter().filter(|item| item.video_count > 0) {
            let root = LibraryRoot::shared(item.source_path.clone());
            if state.library.roots.len() < library::MAX_ROOTS
                && !state.library.roots.iter().any(|old| old.id == root.id)
            {
                state.library.roots.push(root);
                state.library.version += 1;
                browsable = true;
            }
        }
        drop(state);
        if browsable {
            self.scan_library(None).await?;
        }
        Ok(added)
    }

    pub async fn add_library_folders(&self, paths: Vec<String>) -> Result<()> {
        if paths.is_empty() || paths.len() > library::MAX_ROOTS {
            bail!(
                "Add between 1 and {} folders at a time.",
                library::MAX_ROOTS
            );
        }
        let added = tokio::task::spawn_blocking(move || {
            paths
                .iter()
                .map(|path| LibraryRoot::inspect(path))
                .collect::<Result<Vec<_>>>()
        })
        .await??;
        {
            let mut state = self.state.write().await;
            let mut roots = state.library.roots.clone();
            for root in added {
                match roots.iter_mut().find(|old| old.id == root.id) {
                    Some(old) => old.saved = true,
                    None => roots.push(root),
                }
            }
            if roots.len() > library::MAX_ROOTS {
                bail!("The movie library can hold {} folders.", library::MAX_ROOTS);
            }
            if let Some(path) = &self.library_path {
                library::save(path, &roots)?;
            }
            state.library.roots = roots;
            state.library.version += 1;
        }
        self.scan_library(None).await
    }

    /// Like removing a share, this revokes active responses immediately.
    fn drop_root(state: &mut AppState, id: Uuid) {
        state.library.roots.retain(|root| root.id != id);
        let before = state.library.movies.clone();
        state.library.movies = Arc::new(
            before
                .iter()
                .filter(|(_, movie)| movie.root != id)
                .map(|(id, movie)| (*id, movie.clone()))
                .collect(),
        );
        state.library.version += 1;
        for transfer in &state.transfers {
            if transfer
                .item_ids
                .iter()
                .any(|item| before.get(item).is_some_and(|movie| movie.root == id))
            {
                transfer.cancel.cancel();
            }
        }
    }

    pub async fn remove_library_folder(&self, id: Uuid) -> Result<()> {
        {
            let mut state = self.state.write().await;
            let mut roots = state.library.roots.clone();
            roots.retain(|root| root.id != id);
            if let Some(path) = &self.library_path {
                library::save(path, &roots)?;
            }
            Self::drop_root(&mut state, id);
        }
        // A file inside two chosen folders is still shared through the other one.
        self.scan_library(None).await
    }

    /// Rescans the library folders. With an age, a recent enough scan is reused.
    pub async fn scan_library(&self, max_age: Option<Duration>) -> Result<()> {
        let _scan = self.library_scan.lock().await;
        let roots = {
            let mut state = self.state.write().await;
            let recent = |at: Instant| max_age.is_some_and(|age| at.elapsed() < age);
            if state.library.scanned.is_some_and(recent) {
                return Ok(());
            }
            // A share that was deleted after its download takes its folder along.
            let gone: Vec<_> = state
                .library
                .roots
                .iter()
                .filter(|root| {
                    !root.saved && !state.items.iter().any(|item| item.source_path == root.path)
                })
                .map(|root| root.id)
                .collect();
            for root in gone {
                Self::drop_root(&mut state, root);
            }
            state.library.scanning = true;
            state.library.roots.clone()
        };
        let result = tokio::task::spawn_blocking(move || library::scan(&roots)).await;
        let mut state = self.state.write().await;
        state.library.scanning = false;
        state.library.scanned = Some(Instant::now());
        let mut scan = result?;
        for root in &mut state.library.roots {
            if let Some(available) = scan.available.get(&root.id) {
                root.available = *available;
            }
        }
        // A folder may have been removed while the scan was running.
        let roots: HashSet<_> = state.library.roots.iter().map(|root| root.id).collect();
        scan.movies.retain(|_, movie| roots.contains(&movie.root));
        if !library::same(&state.library.movies, &scan.movies) {
            state.library.movies = Arc::new(scan.movies);
            state.library.version += 1;
        }
        Ok(())
    }

    pub async fn remove_item(&self, id: Uuid) -> Result<()> {
        let mut state = self.state.write().await;
        if state.deleting.contains(&id) {
            bail!("This source is being deleted after a confirmed download.");
        }
        let path = state
            .items
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.source_path.clone());
        state.items.retain(|item| item.id != id);
        let root = state
            .library
            .roots
            .iter()
            .find(|root| !root.saved && Some(&root.path) == path.as_ref())
            .map(|root| root.id);
        if let Some(root) = root {
            Self::drop_root(&mut state, root);
        }
        // Removing a share revokes active responses for that item immediately.
        for transfer in &state.transfers {
            if transfer.item_ids.contains(&id) {
                transfer.cancel.cancel();
            }
        }
        drop(state);
        if root.is_some() {
            self.scan_library(None).await?;
        }
        Ok(())
    }

    pub async fn set_delete(
        &self,
        id: Uuid,
        enabled: bool,
        confirm_path: Option<String>,
    ) -> Result<()> {
        let mut state = self.state.write().await;
        if state
            .transfers
            .iter()
            .any(|t| t.item_ids.contains(&id) && t.status.load(Ordering::Acquire) == 0)
        {
            bail!("Wait for active transfers to finish before changing deletion.");
        }
        let item = state
            .items
            .iter_mut()
            .find(|item| item.id == id)
            .context("Share no longer exists")?;
        if enabled && confirm_path.as_deref() != item.source_path.to_str() {
            bail!("Explicit confirmation of the original source path is required.");
        }
        item.delete_after = enabled;
        Ok(())
    }

    /// Tracks a response. Requests from one tap share the first request's transfer;
    /// the returned generation identifies which bytes still count towards it.
    pub async fn register(
        &self,
        transfer: Arc<Transfer>,
        restart: bool,
    ) -> Result<(Arc<Transfer>, u64)> {
        let mut state = self.state.write().await;
        if !state.server.online || transfer.item_ids.iter().any(|id| state.item(*id).is_none()) {
            bail!("This share is no longer available.");
        }
        if state
            .transfers
            .iter()
            .map(|transfer| transfer.live())
            .sum::<usize>()
            >= 64
        {
            bail!("The server is busy. Try again shortly.");
        }
        if let Some(existing) = state.transfers.iter().find(|t| t.accepts(&transfer)) {
            let sources = std::mem::take(&mut *transfer.sources.lock().expect("source lock"));
            *existing.sources.lock().expect("source lock") = sources;
            existing.eligible.lock().expect("receipt lock").clear();
            *existing.note.lock().expect("note lock") = None;
            let generation = existing.join(restart);
            existing.status.store(0, Ordering::Release);
            return Ok((existing.clone(), generation));
        }
        let retained_metadata: usize = state
            .transfers
            .iter()
            .chain(std::iter::once(&transfer))
            .map(|transfer| {
                transfer
                    .sources
                    .lock()
                    .expect("source lock")
                    .iter()
                    .map(|source| 64 + source.path.as_os_str().len() * 2)
                    .sum::<usize>()
            })
            .sum();
        if retained_metadata > 64 * 1024 * 1024 {
            bail!("Confirm pending folder downloads before creating more archives.");
        }
        while state.transfers.len() >= 256 {
            let Some(index) = state.transfers.iter().rposition(|t| {
                t.status.load(Ordering::Acquire) != 0
                    && t.eligible.lock().expect("receipt lock").is_empty()
            }) else {
                bail!("Complete pending download confirmations before starting more transfers.")
            };
            state.transfers.remove(index);
        }
        let generation = transfer.join(false);
        state.transfers.push_front(transfer.clone());
        Ok((transfer, generation))
    }

    /// Ends one response. A grouped delivery settles once its last response ends.
    pub async fn finish(&self, transfer: Arc<Transfer>, generation: u64, status: u8) {
        let mut state = self.state.write().await;
        let (status, epoch) = {
            let mut delivery = transfer.delivery.lock().expect("delivery lock");
            delivery.live -= 1;
            if transfer.request.is_none() {
                (status, None)
            } else {
                if delivery.generation == generation {
                    delivery.archive_done |= transfer.archive && status == 1;
                    delivery.failed |= status == 3;
                }
                if delivery.live > 0 {
                    return;
                }
                let complete = if transfer.archive {
                    delivery.archive_done
                } else {
                    transfer.total == Some(transfer.bytes.load(Ordering::Relaxed))
                };
                if complete {
                    (1, None)
                } else if delivery.failed {
                    (3, None)
                } else {
                    (2, Some(delivery.epoch))
                }
            }
        };
        if let Some(epoch) = epoch.filter(|_| !transfer.cancel.is_cancelled()) {
            drop(state);
            let manager = self.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = transfer.cancel.cancelled() => {}
                    _ = tokio::time::sleep(HANDOFF_GRACE) => {}
                }
                let mut state = manager.state.write().await;
                let idle = {
                    let delivery = transfer.delivery.lock().expect("delivery lock");
                    delivery.live == 0 && delivery.epoch == epoch
                };
                if idle {
                    // Leaving a film early is a normal end, not a cancelled delivery.
                    let status = if transfer.preview { 1 } else { 2 };
                    manager.settle(&mut state, &transfer, status);
                }
            });
            return;
        }
        self.settle(&mut state, &transfer, status);
    }

    fn settle(&self, state: &mut AppState, transfer: &Arc<Transfer>, status: u8) {
        let status = if status == 1 && transfer.cancel.is_cancelled() {
            2
        } else {
            status
        };
        if transfer
            .status
            .compare_exchange(0, status, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        if status != 1 || transfer.preview {
            transfer.sources.lock().expect("source lock").clear();
            return;
        }
        let mut complete = if transfer.archive {
            transfer.item_ids.clone()
        } else {
            Vec::new()
        };
        for segment in &transfer.coverage {
            let key = (transfer.peer_id, segment.item, segment.etag.clone());
            let ranges = state.coverage.entry(key).or_default();
            ranges.push((segment.start, segment.end));
            ranges.sort_unstable();
            let mut merged: Vec<(u64, u64)> = Vec::new();
            for &(start, end) in ranges.iter() {
                if let Some(last) = merged.last_mut() {
                    if start <= last.1.saturating_add(1) {
                        last.1 = last.1.max(end);
                        continue;
                    }
                }
                merged.push((start, end));
            }
            *ranges = merged;
            if segment.length == 0
                || (ranges.len() == 1 && ranges[0].0 == 0 && ranges[0].1 == segment.length - 1)
            {
                complete.push(segment.item);
            }
        }
        complete.sort_unstable();
        complete.dedup();
        let deletions: Vec<_> = complete
            .iter()
            .filter(|id| state.items.iter().any(|i| i.id == **id && i.delete_after))
            .copied()
            .collect();
        *transfer.eligible.lock().expect("receipt lock") = deletions.clone();
        if deletions.is_empty() {
            transfer.sources.lock().expect("source lock").clear();
        }
        // A browser may fetch a small file twice while handing it over; announce it once.
        if !complete.is_empty() && !transfer.announced.swap(true, Ordering::AcqRel) {
            let _ = self.events.send(AppEvent::TransferCompleted {
                name: transfer.name.clone(),
                device: transfer.device.clone(),
            });
            if state.settings.auto_stop && deletions.is_empty() {
                let cancel = state.session_cancel.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    cancel.cancel();
                });
            }
        }
    }

    pub async fn acknowledge(&self, id: Uuid, peer: Uuid) -> Result<String> {
        let (transfer, items, auto_stop, cancel) = {
            let mut state = self.state.write().await;
            let transfer = state
                .transfers
                .iter()
                .find(|t| t.id == id && t.peer_id == peer)
                .cloned()
                .context("Download receipt not found")?;
            if transfer.status.load(Ordering::Acquire) != 1 {
                bail!("The download has not finished.");
            }
            if transfer.confirmed.load(Ordering::Acquire) {
                return Ok("Download already confirmed.".into());
            }
            let ids = transfer.eligible.lock().expect("receipt lock").clone();
            if state.transfers.iter().any(|t| {
                t.status.load(Ordering::Acquire) == 0
                    && t.item_ids.iter().any(|id| ids.contains(id))
            }) {
                bail!("Another peer is downloading this source. Confirm again when it finishes.");
            }
            if ids.iter().any(|id| state.deleting.contains(id)) {
                bail!("A confirmation for this source is already being processed.");
            }
            let items: Vec<_> = state
                .items
                .iter()
                .filter(|item| item.delete_after && ids.contains(&item.id))
                .cloned()
                .collect();
            for item in &items {
                state.deleting.insert(item.id);
            }
            transfer.confirmed.store(true, Ordering::Release);
            (
                transfer,
                items,
                state.settings.auto_stop,
                state.session_cancel.clone(),
            )
        };
        let mut errors = Vec::new();
        for item in items {
            let sources = transfer.sources.lock().expect("source lock").clone();
            let copy = item.clone();
            let result =
                tokio::task::spawn_blocking(move || files::delete_confirmed(&copy, &sources)).await;
            let mut state = self.state.write().await;
            state.deleting.remove(&item.id);
            match result {
                Ok(Ok(())) => state.items.retain(|i| i.id != item.id),
                other => {
                    errors.push(format!("{}: {:?}", item.name, other));
                    if let Some(item) = state.items.iter_mut().find(|i| i.id == item.id) {
                        item.delete_after = false;
                    }
                }
            }
        }
        let message = if errors.is_empty() {
            "Download confirmed. Thank you!".into()
        } else {
            format!(
                "Download saved; source cleanup needs attention: {}",
                errors.join("; ")
            )
        };
        *transfer.note.lock().expect("note lock") = Some(message.clone());
        transfer.eligible.lock().expect("receipt lock").clear();
        transfer.sources.lock().expect("source lock").clear();
        if !errors.is_empty() {
            let _ = self.events.send(AppEvent::Notice {
                message: message.clone(),
            });
        }
        if auto_stop {
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(2)).await;
                cancel.cancel();
            });
        }
        Ok(message)
    }

    pub fn random_pin() -> String {
        format!("{:06}", rand::thread_rng().gen_range(0..1_000_000))
    }
}
