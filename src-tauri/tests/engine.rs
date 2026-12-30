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
