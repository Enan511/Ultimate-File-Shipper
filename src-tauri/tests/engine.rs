use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header, Method, Request, Response, StatusCode},
    Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::{
    io::{Cursor, Read},
    net::SocketAddr,
    sync::{atomic::Ordering, Arc},
    time::Duration,
};
use tempfile::TempDir;
use tower::ServiceExt;
use ufs::{
    auth::Security,
    files::SharedItem,
    server,
    state::{Manager, ServerInfo, Transfer},
};

async fn setup() -> (Manager, Router, TempDir) {
    let manager = Manager::new(None);
    {
        let mut state = manager.state.write().await;
        state.security = Some(Security::new("4821"));
        state.server = ServerInfo {
            online: true,
            port: 8080,
            url: Some("http://127.0.0.1:8080".into()),
            pin: "4821".into(),
            ..Default::default()
        };
    }
    let router = server::router(manager.clone());
    (manager, router, tempfile::tempdir().unwrap())
}
fn request(method: Method, uri: &str, cookie: Option<&str>) -> axum::http::request::Builder {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "127.0.0.1:8080");
    request = request.extension(ConnectInfo(
        "192.168.1.40:32100".parse::<SocketAddr>().unwrap(),
    ));
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
    }
    request
}
async fn login(router: &Router) -> String {
    let response = router
        .clone()
        .oneshot(
            request(Method::POST, "/api/auth", None)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"pin":"4821"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("SameSite=Strict"));
    assert!(cookie.contains("Max-Age=1800"));
    cookie.split(';').next().unwrap().into()
}
async fn bytes(response: Response<Body>) -> bytes::Bytes {
    response.into_body().collect().await.unwrap().to_bytes()
}
async fn body_json(response: Response<Body>) -> Value {
    serde_json::from_slice(&bytes(response).await).unwrap()
}
async fn add(manager: &Manager, dir: &TempDir, name: &str, content: &[u8]) -> SharedItem {
    let path = dir.path().join(name);
    std::fs::write(&path, content).unwrap();
    manager
        .add_paths(vec![path.to_string_lossy().into_owned()])
        .await
        .unwrap()
        .remove(0)
}
async fn finished(manager: &Manager, id: &str) -> Arc<Transfer> {
    for _ in 0..100 {
        let transfer = manager
            .state
            .read()
            .await
            .transfers
            .iter()
            .find(|t| t.id.to_string() == id)
            .cloned()
            .unwrap();
        if transfer.status.load(Ordering::Acquire) != 0 {
            return transfer;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("transfer was never finalized")
}

#[tokio::test]
async fn every_download_is_authenticated_and_public_listing_never_leaks_paths() {
    let (manager, router, dir) = setup().await;
    let item = add(&manager, &dir, "secret.txt", b"hello").await;
    for uri in [
        "/api/files".to_string(),
        "/api/download/all".into(),
        format!("/api/download/{}", item.id),
        format!("/api/preview/{}", item.id),
        "/api/activity".into(),
    ] {
        let response = router
            .clone()
            .oneshot(
                request(Method::GET, &uri, None)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }
    let cookie = login(&router).await;
    let response = router
        .clone()
        .oneshot(
            request(Method::GET, "/api/files", Some(&cookie))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let data = body_json(response).await;
    assert_eq!(data["items"][0]["name"], "secret.txt");
    assert!(data["items"][0].get("sourcePath").is_none());
    let forged = cookie + "x";
    let response = router
        .oneshot(
            request(Method::GET, "/api/files", Some(&forged))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn byte_ranges_support_suffix_resume_multipart_and_if_range() {
    let (manager, router, dir) = setup().await;
    let content: Vec<u8> = (0..=255).cycle().take(1024).collect();
    let item = add(&manager, &dir, "range.bin", &content).await;
    let cookie = login(&router).await;
    let uri = format!("/api/download/{}", item.id);
    for (range, start, end) in [
        ("bytes=100-199", 100, 200),
        ("bytes=1000-", 1000, 1024),
        ("bytes=-24", 1000, 1024),
        ("bytes=1020-99999", 1020, 1024),
    ] {
        let response = router
            .clone()
            .oneshot(
                request(Method::GET, &uri, Some(&cookie))
                    .header(header::RANGE, range)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            response.headers()[header::CONTENT_LENGTH],
            (end - start).to_string()
        );
        assert_eq!(bytes(response).await.as_ref(), &content[start..end]);
    }
    let response = router
        .clone()
        .oneshot(
            request(Method::GET, &uri, Some(&cookie))
                .header(header::RANGE, "bytes=0-3,100-103")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert!(response.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("multipart/byteranges; boundary="));
    let length: usize = response.headers()[header::CONTENT_LENGTH]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    let body = bytes(response).await;
    assert_eq!(length, body.len());
    assert!(body.windows(4).any(|part| part == &content[0..4]));
    assert!(body.windows(4).any(|part| part == &content[100..104]));
    let response = router
        .clone()
        .oneshot(
            request(Method::GET, &uri, Some(&cookie))
                .header(header::RANGE, "bytes=1024-")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes */1024");
    let response = router
        .clone()
        .oneshot(
            request(Method::GET, &uri, Some(&cookie))
                .header(header::RANGE, "bytes=10-19")
                .header(header::IF_RANGE, "\"old-version\"")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(bytes(response).await.as_ref(), content);
    let response = router
        .clone()
        .oneshot(
            request(Method::HEAD, &uri, Some(&cookie))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.headers()[header::CONTENT_LENGTH], "1024");
    let etag = response.headers()[header::ETAG].clone();
    assert!(bytes(response).await.is_empty());
    let response = router
        .oneshot(
            request(Method::GET, &uri, Some(&cookie))
                .header(header::IF_NONE_MATCH, etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_MODIFIED);
    assert!(bytes(response).await.is_empty());
}

#[tokio::test]
async fn folders_zip_without_staging_and_keep_empty_directories() {
    let (manager, router, dir) = setup().await;
    let folder = dir.path().join("Delivery");
    std::fs::create_dir_all(folder.join("empty")).unwrap();
    std::fs::write(folder.join("a.txt"), b"streamed original").unwrap();
    std::fs::write(folder.join("photo.txt"), b"another original").unwrap();
    let item = manager
        .add_paths(vec![folder.to_string_lossy().into_owned()])
        .await
        .unwrap()
        .remove(0);
    let cookie = login(&router).await;
    let response = router
        .clone()
        .oneshot(
            request(
                Method::GET,
                &format!("/api/download/{}", item.id),
                Some(&cookie),
            )
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.headers()[header::ACCEPT_RANGES], "none");
    assert!(response.headers().get(header::CONTENT_LENGTH).is_none());
    let data = bytes(response).await;
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).unwrap();
    let mut text = String::new();
    zip.by_name("Delivery/a.txt")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, "streamed original");
    assert!(zip.by_name("Delivery/empty/").unwrap().is_dir());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    assert_eq!(std::fs::read_dir(folder).unwrap().count(), 3);
}

#[tokio::test]
async fn file_streams_are_bounded_and_disconnects_are_cancelled() {
    let (manager, router, dir) = setup().await;
    let item = add(&manager, &dir, "bounded.bin", &vec![42; 4 * 1024 * 1024]).await;
    let cookie = login(&router).await;
    let response = router
        .oneshot(
            request(
                Method::GET,
                &format!("/api/download/{}", item.id),
                Some(&cookie),
            )
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
    let id = response.headers()["x-ufs-transfer-id"]
        .to_str()
        .unwrap()
        .to_owned();
    let mut body = response.into_body();
    let first = body.frame().await.unwrap().unwrap().into_data().unwrap();
    assert!(!first.is_empty() && first.len() <= 64 * 1024);
    // Mobile browsers can suspend page polling while native downloads continue.
    for peer in manager.state.write().await.peers.values_mut() {
        peer.last_seen = std::time::Instant::now() - Duration::from_secs(60);
    }
    assert_eq!(manager.snapshot().await.peers.len(), 1);
    drop(body);
    let transfer = finished(&manager, &id).await;
    assert_eq!(transfer.status.load(Ordering::Acquire), 2);
    assert!(transfer.bytes.load(Ordering::Relaxed) < item.size);
    assert!(item.source_path.exists());
    assert!(manager.snapshot().await.peers.is_empty());
}

#[tokio::test]
async fn source_deletion_requires_host_confirmation_full_coverage_and_receiver_receipt() {
    let (manager, router, dir) = setup().await;
    let item = add(&manager, &dir, "receipt.txt", b"abcdefghij").await;
    assert!(manager.set_delete(item.id, true, None).await.is_err());
    manager
        .set_delete(
            item.id,
            true,
            Some(item.source_path.to_string_lossy().into_owned()),
        )
        .await
        .unwrap();
    let cookie = login(&router).await;
    let uri = format!("/api/download/{}", item.id);
    let mut final_id = String::new();
    for (range, complete) in [("bytes=0-4", false), ("bytes=5-9", true)] {
        let response = router
            .clone()
            .oneshot(
                request(Method::GET, &uri, Some(&cookie))
                    .header(header::RANGE, range)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        final_id = response.headers()["x-ufs-transfer-id"]
            .to_str()
            .unwrap()
            .into();
        bytes(response).await;
        let transfer = finished(&manager, &final_id).await;
        assert_eq!(transfer.status.load(Ordering::Acquire), 1);
        assert_eq!(!transfer.eligible.lock().unwrap().is_empty(), complete);
        assert!(
            item.source_path.exists(),
            "sending a body must never delete a source"
        );
    }
    let response = router
        .oneshot(
            request(Method::POST, &format!("/api/ack/{final_id}"), Some(&cookie))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(!item.source_path.exists());
    assert!(manager.state.read().await.items.is_empty());
}

#[tokio::test]
async fn previews_and_changed_sources_are_never_deleted() {
    let (manager, router, dir) = setup().await;
    let item = add(
        &manager,
        &dir,
        "preview.png",
        b"not a real image, but streaming is independent",
    )
    .await;
    manager
        .set_delete(
            item.id,
            true,
            Some(item.source_path.to_string_lossy().into_owned()),
        )
        .await
        .unwrap();
    let cookie = login(&router).await;
    let response = router
        .clone()
        .oneshot(
            request(
                Method::GET,
                &format!("/api/preview/{}", item.id),
                Some(&cookie),
            )
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
    let id = response.headers()["x-ufs-transfer-id"]
        .to_str()
        .unwrap()
        .to_owned();
    bytes(response).await;
    assert!(finished(&manager, &id)
        .await
        .eligible
        .lock()
        .unwrap()
        .is_empty());
    assert!(item.source_path.exists());
    let response = router
        .clone()
        .oneshot(
            request(
                Method::GET,
                &format!("/api/download/{}", item.id),
                Some(&cookie),
            )
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
    let id = response.headers()["x-ufs-transfer-id"]
        .to_str()
        .unwrap()
        .to_owned();
    bytes(response).await;
    finished(&manager, &id).await;
    std::fs::write(&item.source_path, b"a changed original").unwrap();
    let response = router
        .clone()
        .oneshot(
            request(Method::POST, &format!("/api/ack/{id}"), Some(&cookie))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(item.source_path.exists());
    let response = router
        .oneshot(
            request(
                Method::GET,
                &format!("/api/download/{}", item.id),
                Some(&cookie),
            )
            .body(Body::empty())
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn guessing_cross_origin_and_rebinding_are_rejected() {
    let (_, router, _) = setup().await;
    let response = router
        .clone()
        .oneshot(
            request(Method::POST, "/api/auth", None)
                .header(header::ORIGIN, "https://evil.test")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"pin":"4821"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .header(header::HOST, "evil.test")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    for n in 0..6 {
        let response = router
            .clone()
            .oneshot(
                request(Method::POST, "/api/auth", None)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"pin":"0000"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            if n < 5 {
                StatusCode::UNAUTHORIZED
            } else {
                StatusCode::TOO_MANY_REQUESTS
            }
        );
    }
}

async fn open(router: &Router, uri: &str, cookie: &str, range: Option<&str>) -> Response<Body> {
    let mut request = request(Method::GET, uri, Some(cookie));
    if let Some(range) = range {
        request = request.header(header::RANGE, range);
    }
    let response = router
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert!(response.status().is_success());
    response
}
async fn read_at_least(body: &mut Body, count: usize) {
    let mut read = 0;
    while read < count {
        read += body
            .frame()
            .await
            .unwrap()
            .unwrap()
            .into_data()
            .unwrap()
            .len();
    }
}

/// Chrome on Android opens three requests for one download and drops the first two
/// as soon as they reach the next slice.
#[tokio::test]
async fn parallel_requests_from_one_tap_are_a_single_completed_transfer() {
    let (manager, router, dir) = setup().await;
    let slice = 1024 * 1024;
    let item = add(&manager, &dir, "movie.bin", &vec![7; 3 * slice]).await;
    manager
        .set_delete(
            item.id,
            true,
            Some(item.source_path.to_string_lossy().into_owned()),
        )
        .await
        .unwrap();
    let mut events = manager.events.subscribe();
    let cookie = login(&router).await;
    let uri = format!("/api/download/{}?request={}", item.id, uuid::Uuid::new_v4());
    let first = open(&router, &uri, &cookie, None).await;
    let id = first.headers()["x-ufs-transfer-id"]
        .to_str()
        .unwrap()
        .to_owned();
    let mut first = first.into_body();
    read_at_least(&mut first, 1).await;
    let second = open(&router, &uri, &cookie, Some(&format!("bytes={slice}-"))).await;
    let third = open(
        &router,
        &uri,
        &cookie,
        Some(&format!("bytes={}-", 2 * slice)),
    )
    .await;
    assert_eq!(second.headers()["x-ufs-transfer-id"], id.as_str());
    assert_eq!(third.headers()["x-ufs-transfer-id"], id.as_str());
    let mut second = second.into_body();
    // Overshoot each boundary: overlapping bytes must only count once.
    read_at_least(&mut first, slice).await;
    drop(first);
    read_at_least(&mut second, slice + 1).await;
    drop(second);
    assert_eq!(bytes(third).await.len(), slice);
    let transfer = finished(&manager, &id).await;
    assert_eq!(transfer.status.load(Ordering::Acquire), 1);
    assert_eq!(transfer.bytes.load(Ordering::Relaxed), item.size);
    assert_eq!(*transfer.eligible.lock().unwrap(), vec![item.id]);
    assert_eq!(manager.state.read().await.transfers.len(), 1);
    assert!(events.try_recv().is_ok());
    assert!(events.try_recv().is_err(), "one delivery, one notification");
}

#[tokio::test]
async fn browser_handoffs_and_resumes_keep_one_transfer_but_real_cancels_show() {
    let (manager, router, dir) = setup().await;
    let size = 2 * 1024 * 1024;
    let item = add(&manager, &dir, "handoff.bin", &vec![9; size]).await;
    let cookie = login(&router).await;
    let uri = format!("/api/download/{}?request={}", item.id, uuid::Uuid::new_v4());
    // A probe is dropped, then the download manager starts over from byte zero.
    let mut probe = open(&router, &uri, &cookie, None).await.into_body();
    read_at_least(&mut probe, size / 2).await;
    drop(probe);
    tokio::time::sleep(Duration::from_millis(100)).await;
    {
        let state = manager.state.read().await;
        assert_eq!(state.transfers[0].status.load(Ordering::Acquire), 0);
    }
    let mut body = open(&router, &uri, &cookie, None).await.into_body();
    read_at_least(&mut body, 1).await;
    let state = manager.state.read().await;
    let transfer = state.transfers[0].clone();
    assert_eq!(state.transfers.len(), 1);
    drop(state);
    assert!(
        transfer.bytes.load(Ordering::Relaxed) < size as u64 / 2,
        "a restart must not inherit the probe's bytes"
    );
    // Abandoning it for real is reported once the handoff window passes.
    drop(body);
    tokio::time::sleep(Duration::from_millis(3600)).await;
    assert_eq!(transfer.status.load(Ordering::Acquire), 2);
    // Resuming later revives the same transfer and finishes it.
    let offset = transfer.bytes.load(Ordering::Relaxed);
    let rest = open(&router, &uri, &cookie, Some(&format!("bytes={offset}-"))).await;
    assert_eq!(transfer.status.load(Ordering::Acquire), 0);
    bytes(rest).await;
    finished(&manager, &transfer.id.to_string()).await;
    assert_eq!(transfer.status.load(Ordering::Acquire), 1);
    // A second tap is a different delivery.
    let again =
        uri.split('?').next().unwrap().to_owned() + &format!("?request={}", uuid::Uuid::new_v4());
    bytes(open(&router, &again, &cookie, None).await).await;
    assert_eq!(manager.state.read().await.transfers.len(), 2);
}

async fn get(
    router: &Router,
    uri: &str,
    cookie: Option<&str>,
    range: Option<&str>,
) -> Response<Body> {
    let mut builder = request(Method::GET, uri, cookie);
    if let Some(range) = range {
        builder = builder.header(header::RANGE, range);
    }
    router
        .clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap()
}
async fn post(router: &Router, uri: &str, cookie: Option<&str>) -> Response<Body> {
    router
        .clone()
        .oneshot(
            request(Method::POST, uri, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}
async fn movies(manager: &Manager, dir: &TempDir) -> std::path::PathBuf {
    let folder = dir.path().join("Movies");
    std::fs::create_dir_all(folder.join("Trilogy/Part 2")).unwrap();
    std::fs::write(folder.join("First Film.mp4"), b"0123456789").unwrap();
    std::fs::write(folder.join("Trilogy/Part 2/Second Film.mkv"), b"abcdefghij").unwrap();
    std::fs::write(folder.join("notes.txt"), b"private notes").unwrap();
    manager
        .add_library_folders(vec![folder.to_string_lossy().into_owned()])
        .await
        .unwrap();
    folder
}
fn find<'a>(library: &'a Value, name: &str) -> &'a Value {
    library["movies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|movie| movie["name"] == name)
        .unwrap_or_else(|| panic!("{name} is missing"))
}

#[tokio::test]
async fn library_folders_list_stream_and_download_only_their_movies() {
    let (manager, router, dir) = setup().await;
    let folder = movies(&manager, &dir).await;
    let denied = get(&router, "/api/library", None, None).await;
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    let cookie = login(&router).await;
    let text = bytes(get(&router, "/api/library", Some(&cookie), None).await).await;
    let text = String::from_utf8(text.to_vec()).unwrap();
    // JSON escapes backslashes, so compare a folder name that is only in the host's path.
    let private = dir.path().file_name().unwrap().to_string_lossy();
    assert!(!text.contains(&*private));
    let library: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(library["movies"].as_array().unwrap().len(), 2);
    assert_eq!(library["roots"][0]["name"], "Movies");
    let film = find(&library, "Second Film.mkv");
    assert_eq!(film["folder"], "Trilogy/Part 2");
    let id = film["id"].as_str().unwrap();
    for route in ["preview", "download"] {
        let uri = format!("/api/{route}/{id}");
        let denied = get(&router, &uri, None, None).await;
        assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
        let part = get(&router, &uri, Some(&cookie), Some("bytes=3-5")).await;
        assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(bytes(part).await.as_ref(), b"def");
    }
    // An unchanged version is answered without repeating the list.
    let uri = format!("/api/library?version={}", library["version"]);
    let same = body_json(get(&router, &uri, Some(&cookie), None).await).await;
    assert!(same.get("movies").is_none());
    // New, replaced, and deleted files are picked up by the next scan.
    std::fs::write(folder.join("New.webm"), b"new").unwrap();
    std::fs::remove_file(folder.join("First Film.mp4")).unwrap();
    std::fs::write(
        folder.join("Trilogy/Part 2/Second Film.mkv"),
        b"longer than before",
    )
    .unwrap();
    let grown = get(&router, &format!("/api/preview/{id}"), Some(&cookie), None).await;
    assert_eq!(bytes(grown).await.as_ref(), b"longer than before");
    manager.scan_library(None).await.unwrap();
    let library = body_json(get(&router, &uri, Some(&cookie), None).await).await;
    assert_eq!(library["movies"].as_array().unwrap().len(), 2);
    find(&library, "New.webm");
    let root = manager.state.read().await.library.roots[0].id;
    manager.remove_library_folder(root).await.unwrap();
    let gone = get(&router, &format!("/api/preview/{id}"), Some(&cookie), None).await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
    assert!(folder.join("New.webm").exists());
}

#[tokio::test]
async fn removing_a_library_folder_stops_streams_but_keeps_overlapping_folders() {
    let (manager, router, dir) = setup().await;
    let folder = movies(&manager, &dir).await;
    std::fs::write(folder.join("Trilogy/Long.mp4"), vec![1; 4 * 1024 * 1024]).unwrap();
    manager
        .add_library_folders(vec![folder.join("Trilogy").to_string_lossy().into_owned()])
        .await
        .unwrap();
    let cookie = login(&router).await;
    let library = body_json(get(&router, "/api/library", Some(&cookie), None).await).await;
    // A movie inside two chosen folders is listed once.
    assert_eq!(library["movies"].as_array().unwrap().len(), 3);
    let uri = format!(
        "/api/preview/{}",
        find(&library, "Long.mp4")["id"].as_str().unwrap()
    );
    let mut stream = get(&router, &uri, Some(&cookie), None).await.into_body();
    stream.frame().await.unwrap().unwrap();
    let root = manager.state.read().await.library.roots[0].id;
    manager.remove_library_folder(root).await.unwrap();
    assert!(stream.collect().await.is_err());
    let library = body_json(get(&router, "/api/library", Some(&cookie), None).await).await;
    assert_eq!(library["movies"].as_array().unwrap().len(), 2);
    let again = get(&router, &uri, Some(&cookie), Some("bytes=0-0")).await;
    assert_eq!(again.status(), StatusCode::PARTIAL_CONTENT);
}

#[tokio::test]
async fn library_folders_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("config/settings.json");
    let manager = Manager::new(Some(settings.clone()));
    let folder = movies(&manager, &dir).await;
    let restarted = Manager::new(Some(settings.clone()));
    restarted.scan_library(None).await.unwrap();
    let view = restarted.snapshot().await.library;
    assert_eq!((view.roots.len(), view.roots[0].movies), (1, 2));
    assert!(view.roots[0].available);
    assert!(!view.roots[0].path.starts_with(r"\\?\"));
    // An unplugged drive stays listed and works again once it is back.
    let away = dir.path().join("Unplugged");
    std::fs::rename(&folder, &away).unwrap();
    let restarted = Manager::new(Some(settings.clone()));
    restarted.scan_library(None).await.unwrap();
    let view = restarted.snapshot().await.library;
    assert_eq!((view.roots.len(), view.roots[0].available), (1, false));
    std::fs::rename(&away, &folder).unwrap();
    restarted.scan_library(None).await.unwrap();
    let view = restarted.snapshot().await.library;
    assert_eq!((view.roots[0].movies, view.roots[0].available), (2, true));
    restarted
        .remove_library_folder(view.roots[0].id)
        .await
        .unwrap();
    let restarted = Manager::new(Some(settings));
    assert!(restarted.snapshot().await.library.roots.is_empty());
}

#[tokio::test]
async fn media_player_links_open_one_movie_until_the_session_is_locked() {
    let (manager, router, dir) = setup().await;
    movies(&manager, &dir).await;
    let shared = add(&manager, &dir, "shared.txt", b"hello").await;
    let cookie = login(&router).await;
    let library = body_json(get(&router, "/api/library", Some(&cookie), None).await).await;
    let id = find(&library, "First Film.mp4")["id"].as_str().unwrap();
    let link_uri = format!("/api/library/{id}/link");
    let denied = post(&router, &link_uri, None).await;
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    let other = format!("/api/library/{}/link", shared.id);
    let other = post(&router, &other, Some(&cookie)).await;
    assert_eq!(other.status(), StatusCode::NOT_FOUND);
    let link = body_json(post(&router, &link_uri, Some(&cookie)).await).await;
    let url = link["url"].as_str().unwrap();
    assert!(url.ends_with("/First%20Film.mp4"));
    // The page's sign-in may run out while the player keeps going.
    for peer in manager.state.write().await.peers.values_mut() {
        peer.expires = 0;
    }
    let part = get(&router, url, None, Some("bytes=2-4")).await;
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(bytes(part).await.as_ref(), b"234");
    let list = get(&router, link["playlist"].as_str().unwrap(), None, None).await;
    let list = String::from_utf8(bytes(list).await.to_vec()).unwrap();
    assert!(list.contains(&format!("http://127.0.0.1:8080{url}")));
    // The link is not a sign-in, and changing it breaks its signature.
    let token = url.split('/').nth(3).unwrap();
    let forged = format!("ufs_session={token}");
    let denied = get(&router, "/api/files", Some(&forged), None).await;
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    let session = cookie.trim_start_matches("ufs_session=");
    let denied = get(&router, &format!("/api/play/{session}/x.mp4"), None, None).await;
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    let cookie = login(&router).await;
    let link = body_json(post(&router, &link_uri, Some(&cookie)).await).await;
    let out = post(&router, "/api/logout", Some(&cookie)).await;
    assert_eq!(out.status(), StatusCode::OK);
    let gone = get(&router, link["url"].as_str().unwrap(), None, None).await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn sessions_are_extended_only_while_watching_or_downloading() {
    let (manager, router, _dir) = setup().await;
    let cookie = login(&router).await;
    let expires = || async {
        manager
            .state
            .read()
            .await
            .peers
            .values()
            .next()
            .unwrap()
            .expires
    };
    let fresh = get(&router, "/api/activity?watching=true", Some(&cookie), None).await;
    assert!(!fresh.headers().contains_key(header::SET_COOKIE));
    let soon = ufs::auth::unix_now() + 60;
    for peer in manager.state.write().await.peers.values_mut() {
        peer.expires = soon;
    }
    let idle = get(&router, "/api/activity", Some(&cookie), None).await;
    assert!(!idle.headers().contains_key(header::SET_COOKIE));
    assert_eq!(expires().await, soon);
    let watching = get(&router, "/api/activity?watching=true", Some(&cookie), None).await;
    let renewed = watching.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(renewed.contains("HttpOnly") && renewed.contains("SameSite=Strict"));
    let renewed = renewed.split(';').next().unwrap().to_owned();
    assert!(expires().await > soon + 1000);
    let files = get(&router, "/api/files", Some(&renewed), None).await;
    assert_eq!(files.status(), StatusCode::OK);
}

#[tokio::test]
async fn seeking_through_a_movie_is_one_viewing_that_ends_normally() {
    let (manager, router, dir) = setup().await;
    movies(&manager, &dir).await;
    let cookie = login(&router).await;
    let library = body_json(get(&router, "/api/library", Some(&cookie), None).await).await;
    let uri = format!(
        "/api/preview/{}?request={}",
        find(&library, "First Film.mp4")["id"].as_str().unwrap(),
        uuid::Uuid::new_v4()
    );
    let mut id = String::new();
    for range in ["bytes=0-3", "bytes=2-5", "bytes=8-"] {
        let response = get(&router, &uri, Some(&cookie), Some(range)).await;
        id = response.headers()["x-ufs-transfer-id"]
            .to_str()
            .unwrap()
            .into();
        bytes(response).await;
    }
    assert_eq!(manager.state.read().await.transfers.len(), 1);
    tokio::time::sleep(Duration::from_millis(3300)).await;
    let view = finished(&manager, &id).await.view();
    assert_eq!(
        (view.status.as_str(), view.bytes, view.preview),
        ("completed", 8, true)
    );
}

#[tokio::test]
async fn a_folder_shared_as_a_zip_can_also_be_browsed_until_it_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("config/settings.json");
    let (_, _, files) = setup().await;
    let manager = Manager::new(Some(settings.clone()));
    {
        let mut state = manager.state.write().await;
        state.security = Some(Security::new("4821"));
        state.server.online = true;
        state.server.url = Some("http://127.0.0.1:8080".into());
    }
    let router = server::router(manager.clone());
    let folder = files.path().join("Shows");
    std::fs::create_dir_all(folder.join("Season 1")).unwrap();
    std::fs::write(folder.join("Season 1/Episode 1.mkv"), b"episode").unwrap();
    std::fs::write(folder.join("cover.jpg"), b"cover").unwrap();
    let plain = files.path().join("Papers");
    std::fs::create_dir(&plain).unwrap();
    std::fs::write(plain.join("letter.txt"), b"hello").unwrap();
    let added = manager
        .add_paths(vec![
            folder.to_string_lossy().into_owned(),
            plain.to_string_lossy().into_owned(),
        ])
        .await
        .unwrap();
    let cookie = login(&router).await;
    let list = body_json(get(&router, "/api/files", Some(&cookie), None).await).await;
    let library = body_json(get(&router, "/api/library", Some(&cookie), None).await).await;
    assert_eq!(library["roots"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["library"], library["roots"][0]["id"]);
    assert!(list["items"][1]["library"].is_null());
    let episode = find(&library, "Episode 1.mkv");
    let uri = format!("/api/preview/{}", episode["id"].as_str().unwrap());
    let played = get(&router, &uri, Some(&cookie), None).await;
    assert_eq!(bytes(played).await.as_ref(), b"episode");
    // Only a folder the host chose to remember is written to disk.
    assert!(Manager::new(Some(settings.clone()))
        .snapshot()
        .await
        .library
        .roots
        .is_empty());
    manager.remove_item(added[0].id).await.unwrap();
    let gone = get(&router, &uri, Some(&cookie), None).await;
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
    manager
        .add_paths(vec![folder.to_string_lossy().into_owned()])
        .await
        .unwrap();
    manager
        .add_library_folders(vec![folder.to_string_lossy().into_owned()])
        .await
        .unwrap();
    assert_eq!(
        Manager::new(Some(settings))
            .snapshot()
            .await
            .library
            .roots
            .len(),
        1
    );
    let id = manager.state.read().await.items.last().unwrap().id;
    manager.remove_item(id).await.unwrap();
    let kept = get(&router, &uri, Some(&cookie), None).await;
    assert_eq!(kept.status(), StatusCode::OK);
}
