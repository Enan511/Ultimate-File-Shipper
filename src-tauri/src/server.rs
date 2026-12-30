use crate::{
    archive,
    auth::{self, Security, COOKIE_NAME, LINK_TTL, TOKEN_TTL},
    files::{self, SharedItem, SourceStamp},
    library,
    state::{ClientLimiter, Manager, NetworkMode, Peer, ServerControl, ServerInfo},
    streaming,
};
use axum::{
    body::Body,
    extract::{ConnectInfo, DefaultBodyLimit, Path, Query, State},
    http::{header, HeaderMap, Method, Request, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub struct ApiError {
    status: StatusCode,
    message: String,
}
impl ApiError {
    pub fn bad(message: &str) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
        }
    }
    pub fn conflict(message: &str) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            message: message.into(),
        }
    }
    pub fn busy() -> Self {
        Self {
            status: StatusCode::TOO_MANY_REQUESTS,
            message: "Too many active downloads. Please try again shortly.".into(),
        }
    }
    pub fn internal(error: impl std::fmt::Display) -> Self {
        tracing::error!(%error, "receiver request failed");
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: "The host could not complete this request.".into(),
        }
    }
    fn unauthorized() -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            message: "Enter the session PIN to continue.".into(),
        }
    }
    fn missing() -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: "This share is no longer available.".into(),
        }
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut response = (self.status, Json(json!({ "error": self.message }))).into_response();
        if self.status == StatusCode::TOO_MANY_REQUESTS {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, "60".parse().unwrap());
        }
        response
    }
}

pub fn router(manager: Manager) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async { Html(include_str!("../web/index.html")) }),
        )
        .route(
            "/receiver.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("../web/receiver.css"),
                )
            }),
        )
        .route(
            "/receiver.js",
            get(|| async {
                (
                    [(
                        header::CONTENT_TYPE,
                        "application/javascript; charset=utf-8",
                    )],
                    include_str!("../web/receiver.js"),
                )
            }),
        )
        .route("/api/auth", post(authenticate))
        .route("/api/logout", post(logout))
        .route("/api/files", get(list_files))
        .route("/api/library", get(list_library))
        .route("/api/library/{id}/link", post(create_link))
        .route("/api/play/{token}/{name}", get(play_link))
        .route("/api/playlist/{token}", get(playlist))
        .route("/api/activity", get(activity))
        .route("/api/download/all", get(download_all))
        .route("/api/download/{id}", get(download_item))
        .route("/api/preview/{id}", get(preview_item))
        .route("/api/ack/{id}", post(acknowledge))
        .fallback(|| async { ApiError::missing() })
        .layer(DefaultBodyLimit::max(2048))
        .layer(middleware::from_fn_with_state(
            manager.clone(),
            security_headers,
        ))
        .with_state(manager)
}

async fn security_headers(
    State(manager): State<Manager>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .unwrap_or("");
    let allowed = {
        let state = manager.state.read().await;
        let advertised = state
            .server
            .url
            .as_deref()
            .and_then(|url| url.split_once("://").map(|(_, host)| host));
        let peer = request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|info| info.0.ip());
        state.server.online
            && (advertised == Some(host)
                || (state.settings.mode == NetworkMode::Global
                    && peer.is_some_and(|ip| ip.is_loopback())
                    && [
                        format!("127.0.0.1:{}", state.server.port),
                        format!("localhost:{}", state.server.port),
                    ]
                    .contains(&host.to_owned())))
    };
    let cross_origin = request.method() == Method::POST
        && (request
            .headers()
            .get("sec-fetch-site")
            .is_some_and(|value| value == "cross-site")
            || request
                .headers()
                .get(header::ORIGIN)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|origin| {
                    origin != format!("http://{host}") && origin != format!("https://{host}")
                }));
    let mut response = if !allowed || cross_origin {
        (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Open the sharing URL provided by the host." })),
        )
            .into_response()
    } else {
        next.run(request).await
    };
    let headers = response.headers_mut();
    streaming::insert_header(headers, "cache-control", "no-store");
    streaming::insert_header(headers, "x-content-type-options", "nosniff");
    streaming::insert_header(headers, "referrer-policy", "no-referrer");
    streaming::insert_header(headers, "x-frame-options", "DENY");
    streaming::insert_header(headers, "content-security-policy", "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob: data:; media-src 'self' blob:; connect-src 'self'; font-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'");
    response
}

fn cookie_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .find_map(|part| {
            let (name, value) = part.trim().split_once('=')?;
            (name == COOKIE_NAME).then_some(value)
        })
}

async fn current_peer(manager: &Manager, headers: &HeaderMap) -> Result<Peer, ApiError> {
    let token = cookie_token(headers).ok_or_else(ApiError::unauthorized)?;
    let mut state = manager.state.write().await;
    let claims = state
        .security
        .as_ref()
        .and_then(|security| security.verify(token))
        .ok_or_else(ApiError::unauthorized)?;
    let peer = state
        .peers
        .get_mut(&claims.peer)
        .filter(|peer| peer.expires > auth::unix_now())
        .ok_or_else(ApiError::unauthorized)?;
    peer.last_seen = Instant::now();
    Ok(peer.clone())
}

async fn client_ip(manager: &Manager, socket: SocketAddr, headers: &HeaderMap) -> IpAddr {
    let state = manager.state.read().await;
    if socket.ip().is_loopback()
        && state.settings.mode == NetworkMode::Global
        && state.server.url.as_deref().is_some_and(|url| {
            url.starts_with("https://")
                && url.strip_prefix("https://")
                    == headers.get(header::HOST).and_then(|h| h.to_str().ok())
        })
    {
        if let Some(ip) = headers
            .get("cf-connecting-ip")
            .and_then(|ip| ip.to_str().ok())
            .and_then(|ip| ip.parse().ok())
        {
            return ip;
        }
    }
    socket.ip()
}

fn session_cookie(token: &str, mode: NetworkMode) -> String {
    let secure = if mode == NetworkMode::Global {
        "; Secure"
    } else {
        ""
    };
    format!("{COOKIE_NAME}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={TOKEN_TTL}{secure}")
}

#[derive(Deserialize)]
struct PinRequest {
    pin: String,
}

async fn authenticate(
    State(manager): State<Manager>,
    ConnectInfo(socket): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<PinRequest>,
) -> Result<Response, ApiError> {
    let ip = client_ip(&manager, socket, &headers).await;
    let mut state = manager.state.write().await;
    let security = state.security.as_mut().ok_or_else(ApiError::unauthorized)?;
    if !security.allow_attempt(ip) {
        return Err(ApiError {
            status: StatusCode::TOO_MANY_REQUESTS,
            message: "Too many PIN attempts. Wait one minute before trying again.".into(),
        });
    }
    if !security.verify_pin(&request.pin) {
        return Err(ApiError {
            status: StatusCode::UNAUTHORIZED,
            message: "That PIN doesn’t match. Check with the host and try again.".into(),
        });
    }
    let existing = cookie_token(&headers)
        .and_then(|token| security.verify(token))
        .map(|claims| claims.peer)
        .filter(|id| state.peers.contains_key(id));
    let id = existing.unwrap_or_else(Uuid::new_v4);
    state.peers.retain(|_, peer| peer.alive());
    if state.peers.len() >= 256 && !state.peers.contains_key(&id) {
        return Err(ApiError::busy());
    }
    let peer = Peer {
        id,
        ip: ip.to_string(),
        device: auth::device_name(
            headers
                .get(header::USER_AGENT)
                .and_then(|agent| agent.to_str().ok())
                .unwrap_or(""),
        )
        .into(),
        last_seen: Instant::now(),
        expires: auth::unix_now() + TOKEN_TTL,
        links_until: 0,
        limiter: Arc::new(ClientLimiter::new(state.settings.bandwidth_mbps)),
        slots: Arc::new(Semaphore::new(8)),
    };
    // Preserve an existing client's aggregate rate limiter and concurrency budget.
    state
        .peers
        .entry(id)
        .and_modify(|old| {
            old.last_seen = peer.last_seen;
            old.expires = peer.expires;
        })
        .or_insert(peer);
    let token = state.security.as_ref().unwrap().issue(id);
    let cookie = session_cookie(&token, state.settings.mode);
    Ok((
        [(header::SET_COOKIE, cookie)],
        Json(json!({ "ok": true, "expiresIn": TOKEN_TTL })),
    )
        .into_response())
}

async fn logout(State(manager): State<Manager>, headers: HeaderMap) -> Result<Response, ApiError> {
    let peer = current_peer(&manager, &headers).await?;
    let mut state = manager.state.write().await;
    state.peers.remove(&peer.id);
    for transfer in &state.transfers {
        if transfer.peer_id == peer.id {
            transfer.cancel.cancel();
        }
    }
    Ok((
        [(
            header::SET_COOKIE,
            format!("{COOKIE_NAME}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0"),
        )],
        Json(json!({ "ok": true })),
    )
        .into_response())
}

async fn list_files(
    State(manager): State<Manager>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    current_peer(&manager, &headers).await?;
    let state = manager.state.read().await;
    let items: Vec<_> = state.items.iter().filter(|item| !state.deleting.contains(&item.id)).map(|item| {
        let library = state.library.roots.iter().find(|root| item.is_directory && root.path == item.source_path).map(|root| root.id);
        json!({ "id": item.id, "name": item.name, "size": item.size, "isDirectory": item.is_directory, "fileCount": item.file_count, "mime": item.mime, "deleteAfter": item.delete_after, "library": library })
    }).collect();
    Ok(Json(json!({ "items": items })))
}

#[derive(Deserialize)]
struct ActivityQuery {
    #[serde(default)]
    watching: bool,
}

async fn activity(
    State(manager): State<Manager>,
    Query(query): Query<ActivityQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let peer = current_peer(&manager, &headers).await?;
    let cookie = renew(&manager, &peer, query.watching).await;
    let state = manager.state.read().await;
    let transfers: Vec<_> = state.transfers.iter().filter(|transfer| transfer.peer_id == peer.id).map(|transfer| {
        let view = transfer.view();
        json!({ "id": view.id, "request": transfer.request, "name": view.name, "total": view.total, "bytes": view.bytes, "status": view.status, "speedBps": view.speed_bps, "etaSeconds": view.eta_seconds, "preview": view.preview, "requiresConfirmation": view.requires_confirmation, "confirmed": view.confirmed })
    }).collect();
    let mut response = Json(json!({ "transfers": transfers })).into_response();
    if let Some(cookie) = cookie.and_then(|cookie| cookie.parse().ok()) {
        response.headers_mut().insert(header::SET_COOKIE, cookie);
    }
    Ok(response)
}

/// Films outlast a sign-in. A session is extended while it is watching or downloading;
/// an idle page still has to unlock again.
async fn renew(manager: &Manager, peer: &Peer, watching: bool) -> Option<String> {
    let now = auth::unix_now();
    if peer.expires > now + TOKEN_TTL - 5 * 60 {
        return None;
    }
    let mut state = manager.state.write().await;
    let busy = watching
        || state.transfers.iter().any(|transfer| {
            transfer.peer_id == peer.id && transfer.status.load(Ordering::Acquire) == 0
        });
    if !busy {
        return None;
    }
    state.peers.get_mut(&peer.id)?.expires = now + TOKEN_TTL;
    let token = state.security.as_ref()?.issue(peer.id);
    Some(session_cookie(&token, state.settings.mode))
}

/// Browsers may turn one tap into several HTTP requests. The page tags each tap,
/// so all of them are tracked as a single transfer.
#[derive(Deserialize)]
struct DownloadQuery {
    request: Option<Uuid>,
}

async fn find_item(manager: &Manager, id: Uuid) -> Result<SharedItem, ApiError> {
    let (mut item, movie) = {
        let state = manager.state.read().await;
        let item = state.item(id).cloned().ok_or_else(ApiError::missing)?;
        (item, !state.items.iter().any(|item| item.id == id))
    };
    if movie {
        // The last scan may predate a finished copy, so use the file as it is now.
        let path = item.stamp.path.clone();
        item.stamp = tokio::task::spawn_blocking(move || SourceStamp::read(&path))
            .await
            .map_err(ApiError::internal)?
            .map_err(|_| ApiError::missing())?;
        item.size = item.stamp.size;
    }
    Ok(item)
}

#[derive(Deserialize)]
struct LibraryQuery {
    version: Option<u64>,
}

async fn list_library(
    State(manager): State<Manager>,
    Query(query): Query<LibraryQuery>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    current_peer(&manager, &headers).await?;
    let (body, stale) = {
        let state = manager.state.read().await;
        let library = &state.library;
        let stale = !library.roots.is_empty()
            && !library.scanning
            && library
                .scanned
                .is_none_or(|at| at.elapsed() >= library::STALE_AFTER);
        let body = if query.version == Some(library.version) {
            json!({ "version": library.version })
        } else {
            // Receivers see folder names below the library, never where it is on the host.
            let roots: Vec<_> = library
                .roots
                .iter()
                .map(|root| json!({ "id": root.id, "name": root.name() }))
                .collect();
            let movies: Vec<_> = library
                .movies
                .values()
                .map(|movie| json!({ "id": movie.item.id, "name": movie.item.name, "root": movie.root, "folder": movie.folder, "size": movie.item.size, "modified": movie.modified }))
                .collect();
            json!({ "version": library.version, "roots": roots, "movies": movies })
        };
        (body, stale)
    };
    if stale {
        // A sleeping disk can be slow, so this answer does not wait for the new scan.
        tokio::spawn(async move {
            if let Err(error) = manager.scan_library(Some(library::STALE_AFTER)).await {
                tracing::error!(%error, "movie library scan failed");
            }
        });
    }
    Ok(Json(body))
}

/// Creates a link for a media player, which cannot share the browser's session cookie.
async fn create_link(
    State(manager): State<Manager>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let peer = current_peer(&manager, &headers).await?;
    let mut state = manager.state.write().await;
    let name = state
        .library
        .movies
        .get(&id)
        .map(|movie| movie.item.name.clone())
        .ok_or_else(ApiError::missing)?;
    let token = state
        .security
        .as_ref()
        .ok_or_else(ApiError::unauthorized)?
        .issue_link(peer.id, id);
    state
        .peers
        .get_mut(&peer.id)
        .ok_or_else(ApiError::unauthorized)?
        .links_until = auth::unix_now() + LINK_TTL;
    Ok(Json(json!({
        "url": play_path(&token, &name),
        "playlist": format!("/api/playlist/{token}"),
    })))
}

/// The name is only there for the player's title and file type detection.
fn play_path(token: &str, name: &str) -> String {
    const KEEP: percent_encoding::AsciiSet = percent_encoding::NON_ALPHANUMERIC
        .remove(b'.')
        .remove(b'-')
        .remove(b'_');
    format!(
        "/api/play/{token}/{}",
        percent_encoding::utf8_percent_encode(&files::safe_name(name), &KEEP)
    )
}

async fn linked_movie(manager: &Manager, token: &str) -> Result<(Peer, SharedItem), ApiError> {
    let (peer, id) = {
        let mut state = manager.state.write().await;
        let claims = state
            .security
            .as_ref()
            .and_then(|security| security.verify_link(token))
            .ok_or_else(ApiError::missing)?;
        // Locking the session or stopping the server removes the peer and its links.
        let peer = state
            .peers
            .get_mut(&claims.peer)
            .filter(|peer| peer.links_until > auth::unix_now())
            .ok_or_else(ApiError::missing)?;
        peer.last_seen = Instant::now();
        (peer.clone(), claims.item)
    };
    if !manager.state.read().await.library.movies.contains_key(&id) {
        return Err(ApiError::missing());
    }
    Ok((peer, find_item(manager, id).await?))
}

async fn play_link(
    State(manager): State<Manager>,
    Path((token, _name)): Path<(String, String)>,
    headers: HeaderMap,
    method: Method,
) -> Result<Response, ApiError> {
    let (peer, item) = linked_movie(&manager, &token).await?;
    // Seeking opens new requests. They all belong to this one viewing.
    let mut viewing = [0; 16];
    viewing.copy_from_slice(&Sha256::digest(token.as_bytes())[..16]);
    let viewing = uuid::Builder::from_random_bytes(viewing).into_uuid();
    streaming::file_response(manager, peer, item, headers, method, true, Some(viewing)).await
}

async fn playlist(
    State(manager): State<Manager>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (_, item) = linked_movie(&manager, &token).await?;
    // The security middleware has already checked this host name.
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .unwrap_or("");
    let tunnel = manager
        .state
        .read()
        .await
        .server
        .url
        .as_deref()
        .is_some_and(|url| url == format!("https://{host}"));
    let scheme = if tunnel { "https" } else { "http" };
    let name = files::safe_name(&item.name);
    Ok((
        [
            (
                header::CONTENT_TYPE,
                "audio/x-mpegurl; charset=utf-8".into(),
            ),
            (
                header::CONTENT_DISPOSITION,
                streaming::disposition(&format!("{name}.m3u8"), false),
            ),
        ],
        format!(
            "#EXTM3U\n#EXTINF:-1,{name}\n{scheme}://{host}{}\n",
            play_path(&token, &item.name)
        ),
    )
        .into_response())
}

async fn download_item(
    State(manager): State<Manager>,
    Path(id): Path<Uuid>,
    Query(query): Query<DownloadQuery>,
    headers: HeaderMap,
    method: Method,
) -> Result<Response, ApiError> {
    let peer = current_peer(&manager, &headers).await?;
    let item = find_item(&manager, id).await?;
    if item.is_directory {
        archive::response(manager, peer, vec![item], method, query.request).await
    } else {
        streaming::file_response(manager, peer, item, headers, method, false, query.request).await
    }
}

async fn preview_item(
    State(manager): State<Manager>,
    Path(id): Path<Uuid>,
    Query(query): Query<DownloadQuery>,
    headers: HeaderMap,
    method: Method,
) -> Result<Response, ApiError> {
    let peer = current_peer(&manager, &headers).await?;
    let item = find_item(&manager, id).await?;
    let media = item.mime.starts_with("video/")
        || item.mime.starts_with("audio/")
        || (item.mime.starts_with("image/") && item.mime != "image/svg+xml");
    if !media || item.is_directory {
        return Err(ApiError::bad(
            "Preview is available for images, audio and video.",
        ));
    }
    streaming::file_response(manager, peer, item, headers, method, true, query.request).await
}

async fn download_all(
    State(manager): State<Manager>,
    Query(query): Query<DownloadQuery>,
    headers: HeaderMap,
    method: Method,
) -> Result<Response, ApiError> {
    let peer = current_peer(&manager, &headers).await?;
    let items = {
        let state = manager.state.read().await;
        state
            .items
            .iter()
            .filter(|item| !state.deleting.contains(&item.id))
            .cloned()
            .collect()
    };
    archive::response(manager, peer, items, method, query.request).await
}

async fn acknowledge(
    State(manager): State<Manager>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let peer = current_peer(&manager, &headers).await?;
    let message = manager.acknowledge(id, peer.id).await.map_err(|_| ApiError::conflict("The download is incomplete, or another peer is still using the source. Please try again shortly."))?;
    Ok(Json(json!({ "message": message })))
}

pub async fn start(manager: Manager) -> anyhow::Result<()> {
    start_on(manager, None).await
}

/// The override is used by the headless developer harness, never exposed through IPC.
pub async fn start_on(manager: Manager, override_ip: Option<Ipv4Addr>) -> anyhow::Result<()> {
    let _lifecycle = manager.lifecycle.lock().await;
    if manager.control.lock().await.is_some() {
        anyhow::bail!("The server is already running.");
    }
    let settings = manager.state.read().await.settings.clone();
    settings.validate()?;
    let ip = if settings.mode == NetworkMode::Global {
        Ipv4Addr::LOCALHOST
    } else if let Some(ip) = override_ip {
        ip
    } else {
        let interfaces = crate::state::interfaces();
        match settings.interface_ip {
            Some(ip) if interfaces.iter().any(|entry| entry.ip == ip) => ip,
            Some(_) => anyhow::bail!(
                "The selected adapter is unavailable. Choose an active network interface."
            ),
            None => interfaces.first().map(|entry| entry.ip).ok_or_else(|| {
                anyhow::anyhow!("No LAN adapter found. Connect to Wi-Fi or Ethernet.")
            })?,
        }
    };
    let listener = match tokio::net::TcpListener::bind((ip, settings.port)).await {
        Ok(listener) => listener,
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
            tokio::net::TcpListener::bind((ip, 0)).await?
        }
        Err(error) => return Err(error.into()),
    };
    let port = listener.local_addr()?.port();
    let pin = if settings.pin.is_empty() {
        Manager::random_pin()
    } else {
        settings.pin.clone()
    };
    let cancel = CancellationToken::new();
    {
        let mut state = manager.state.write().await;
        state.security = Some(Security::new(&pin));
        state.peers.clear();
        state.coverage.clear();
        state.started = Some(Instant::now());
        state.session_cancel = cancel.clone();
        state.server = ServerInfo {
            online: true,
            port,
            pin,
            url: (settings.mode == NetworkMode::Lan).then(|| format!("http://{ip}:{port}")),
            tunnel_status: if settings.mode == NetworkMode::Global {
                "connecting"
            } else {
                "disabled"
            }
            .into(),
            last_error: None,
        };
    }
    let tunnel = if settings.mode == NetworkMode::Global {
        match crate::tunnel::Tunnel::start(port).await {
            Ok(tunnel) => {
                let mut state = manager.state.write().await;
                state.server.url = Some(tunnel.url.clone());
                state.server.tunnel_status = "connected".into();
                Some(tunnel)
            }
            Err(error) => {
                reset(&manager, Some(error.to_string())).await;
                return Err(error);
            }
        }
    } else {
        None
    };
    let copy = manager.clone();
    let token = cancel.clone();
    let (ready, wait) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(async move {
        let _ = wait.await;
        let maintenance_manager = copy.clone();
        let maintenance_token = token.clone();
        let maintenance = tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(1));
            loop {
                tokio::select! { _ = maintenance_token.cancelled() => break, _ = interval.tick() => {} }
                let mut state = maintenance_manager.state.write().await;
                let expired: Vec<_> = state
                    .peers
                    .values()
                    .filter(|peer| {
                        !peer.alive()
                            && !state.transfers.iter().any(|transfer| {
                                transfer.peer_id == peer.id
                                    && transfer.status.load(Ordering::Acquire) == 0
                            })
                    })
                    .map(|peer| peer.id)
                    .collect();
                for id in &expired {
                    state.peers.remove(id);
                }
                state
                    .coverage
                    .retain(|(peer, _, _), _| !expired.contains(peer));
                if state.settings.expires_minutes.is_some_and(|minutes| {
                    state
                        .started
                        .is_some_and(|at| at.elapsed() >= Duration::from_secs(minutes * 60))
                }) {
                    maintenance_token.cancel();
                }
                drop(state);
                let disconnected = {
                    let mut control = maintenance_manager.control.lock().await;
                    control
                        .as_mut()
                        .and_then(|control| control.tunnel.as_mut())
                        .is_some_and(|tunnel| tunnel.exited())
                };
                if disconnected {
                    maintenance_manager.state.write().await.server.last_error = Some(
                        "The internet tunnel disconnected. Restart the server to reconnect.".into(),
                    );
                    maintenance_token.cancel();
                }
            }
        });
        let result = axum::serve(
            listener,
            router(copy.clone()).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(token.clone().cancelled_owned())
        .await;
        token.cancel();
        maintenance.abort();
        if let Some(mut control) = copy.control.lock().await.take() {
            if let Some(tunnel) = &mut control.tunnel {
                tunnel.stop().await;
            }
        }
        let error = result.err().map(|error| error.to_string());
        reset(&copy, error).await;
    });
    *manager.control.lock().await = Some(ServerControl {
        cancel,
        task,
        tunnel,
    });
    let _ = ready.send(());
    Ok(())
}

async fn reset(manager: &Manager, error: Option<String>) {
    let mut state = manager.state.write().await;
    state.session_cancel.cancel();
    state.security = None;
    state.peers.clear();
    state.coverage.clear();
    state.started = None;
    state.server.online = false;
    state.server.url = None;
    state.server.pin.clear();
    state.server.tunnel_status = "disabled".into();
    if error.is_some() {
        state.server.last_error = error;
    }
}

pub async fn stop(manager: Manager) -> anyhow::Result<()> {
    let _lifecycle = manager.lifecycle.lock().await;
    let control = manager.control.lock().await.take();
    if let Some(mut control) = control {
        control.cancel.cancel();
        if let Some(tunnel) = &mut control.tunnel {
            tunnel.stop().await;
        }
        if tokio::time::timeout(Duration::from_secs(3), &mut control.task)
            .await
            .is_err()
        {
            control.task.abort();
            let _ = control.task.await;
        }
    }
    reset(&manager, None).await;
    Ok(())
}
