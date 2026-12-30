use crate::{
    files::{self, SharedItem},
    range::{parse_range, RangeResult},
    state::{Coverage, Manager, Peer, Transfer, TransferPlan},
};
use axum::{
    body::Body,
    http::{header, HeaderMap, HeaderValue, Method, Response, StatusCode},
};
use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use std::{
    io,
    sync::{atomic::Ordering, Arc},
};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt},
    sync::OwnedSemaphorePermit,
};

pub const CHUNK_SIZE: usize = 64 * 1024;

pub struct TransferGuard {
    manager: Manager,
    pub transfer: Arc<Transfer>,
    generation: u64,
    status: u8,
    _permit: OwnedSemaphorePermit,
    pub producer: Option<tokio::task::AbortHandle>,
    pub archive_permit: Option<OwnedSemaphorePermit>,
}

impl TransferGuard {
    pub fn new(
        manager: Manager,
        (transfer, generation): (Arc<Transfer>, u64),
        permit: OwnedSemaphorePermit,
    ) -> Self {
        Self {
            manager,
            transfer,
            generation,
            status: 2,
            _permit: permit,
            producer: None,
            archive_permit: None,
        }
    }
    pub fn done(&mut self) {
        self.status = 1;
    }
    pub fn check<T>(&mut self, result: io::Result<T>) -> io::Result<T> {
        if let Err(error) = &result {
            if error.kind() != io::ErrorKind::Interrupted {
                self.status = 3;
                *self.transfer.note.lock().expect("note lock") =
                    Some("The source could not be read completely.".into());
            }
        }
        result
    }
    pub async fn chunk(&mut self, bytes: usize, peer: &Peer) -> io::Result<()> {
        if self.transfer.cancel.is_cancelled() {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Transfer cancelled",
            ));
        }
        peer.limiter.wait(bytes, &self.transfer.cancel).await?;
        // Grouped files are measured by the offsets they cover instead.
        if self.transfer.request.is_none() || self.transfer.archive {
            self.transfer.count(self.generation, bytes as u64);
        }
        self.manager
            .bytes
            .fetch_add(bytes as u64, Ordering::Relaxed);
        Ok(())
    }
    fn cover(&self, start: u64, length: u64) {
        if self.transfer.request.is_some() {
            self.transfer.cover(self.generation, start, length);
        }
    }
}

impl Drop for TransferGuard {
    fn drop(&mut self) {
        if let Some(producer) = &self.producer {
            producer.abort();
        }
        let manager = self.manager.clone();
        let transfer = self.transfer.clone();
        // Hyper may drop a Content-Length body immediately after its final frame,
        // without polling for another None. All promised bytes have been offered
        // to the transport at that point; receiver receipts remain separate.
        let generation = self.generation;
        let status = if self.status == 2
            && self.transfer.request.is_none()
            && !self.transfer.cancel.is_cancelled()
            && self.transfer.total == Some(self.transfer.bytes.load(Ordering::Relaxed))
        {
            1
        } else {
            self.status
        };
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                manager.finish(transfer, generation, status).await;
            });
        }
    }
}

pub fn disposition(name: &str, inline: bool) -> String {
    let fallback: String = files::safe_name(name)
        .chars()
        .map(|c| if c.is_ascii() { c } else { '_' })
        .collect();
    format!(
        "{}; filename=\"{}\"; filename*=UTF-8''{}",
        if inline { "inline" } else { "attachment" },
        fallback,
        utf8_percent_encode(name, NON_ALPHANUMERIC)
    )
}

fn if_range_matches(headers: &HeaderMap, item: &SharedItem) -> bool {
    let Some(value) = headers
        .get(header::IF_RANGE)
        .and_then(|value| value.to_str().ok())
    else {
        return true;
    };
    if value.starts_with('"') {
        value == item.stamp.etag()
    } else {
        httpdate::parse_http_date(value).is_ok_and(|at| {
            item.stamp
                .modified
                .duration_since(at)
                .unwrap_or_default()
                .as_secs()
                == 0
                && item.stamp.modified <= at + std::time::Duration::from_secs(1)
        })
    }
}

fn io_error(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

pub async fn file_response(
    manager: Manager,
    peer: Peer,
    item: SharedItem,
    headers: HeaderMap,
    method: Method,
    preview: bool,
    request: Option<uuid::Uuid>,
) -> Result<Response<Body>, crate::server::ApiError> {
    use crate::server::ApiError;
    let mut file = files::open_checked(&item.stamp, &item.source_path)
        .await
        .map_err(|_| {
            ApiError::conflict(
                "The source changed or is unavailable. Ask the host to add it again.",
            )
        })?;
    let etag = item.stamp.etag();
    let last_modified = httpdate::fmt_http_date(item.stamp.modified);
    let mut builder = Response::builder()
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ETAG, &etag)
        .header(header::LAST_MODIFIED, last_modified)
        .header(
            header::CONTENT_DISPOSITION,
            disposition(&item.name, preview),
        );
    let modified_seconds = item
        .stamp
        .modified
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let date_precondition = |name: header::HeaderName| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| httpdate::parse_http_date(value).ok())
            .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|at| at.as_secs())
    };
    let matches = |value: &str, weak: bool| {
        value.split(',').any(|value| {
            let value = value.trim();
            value == "*"
                || (if weak {
                    value.strip_prefix("W/").unwrap_or(value)
                } else {
                    value
                }) == etag
        })
    };
    if headers
        .get(header::IF_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| !matches(value, false))
        || (!headers.contains_key(header::IF_MATCH)
            && date_precondition(header::IF_UNMODIFIED_SINCE)
                .is_some_and(|at| modified_seconds > at))
    {
        return Ok(builder
            .status(StatusCode::PRECONDITION_FAILED)
            .header(header::CONTENT_LENGTH, 0)
            .body(Body::empty())
            .unwrap());
    }
    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| matches(value, true))
        || (!headers.contains_key(header::IF_NONE_MATCH)
            && date_precondition(header::IF_MODIFIED_SINCE)
                .is_some_and(|at| modified_seconds <= at))
    {
        return Ok(builder
            .status(StatusCode::NOT_MODIFIED)
            .body(Body::empty())
            .unwrap());
    }
    let parsed = if method == Method::GET && if_range_matches(&headers, &item) {
        headers
            .get(header::RANGE)
            .and_then(|value| value.to_str().ok())
            .map(|range| parse_range(range, item.size))
            .unwrap_or(RangeResult::Ignore)
    } else {
        RangeResult::Ignore
    };
    if parsed == RangeResult::Unsatisfiable {
        return Ok(builder
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{}", item.size))
            .header(header::CONTENT_LENGTH, 0)
            .body(Body::empty())
            .unwrap());
    }
    let partial = matches!(&parsed, RangeResult::Ranges(_));
    let ranges = match parsed {
        RangeResult::Ranges(ranges) => ranges,
        _ if item.size > 0 => std::iter::once(0..=item.size - 1).collect(),
        _ => Vec::new(),
    };
    let boundary = format!("ufs-{}", uuid::Uuid::new_v4().simple());
    let multipart = ranges.len() > 1;
    let prefix = |range: &std::ops::RangeInclusive<u64>| {
        format!(
            "--{boundary}\r\nContent-Type: {}\r\nContent-Range: bytes {}-{}/{}\r\n\r\n",
            item.mime,
            range.start(),
            range.end(),
            item.size
        )
    };
    let ending = format!("--{boundary}--\r\n");
    let length = ranges
        .iter()
        .try_fold(0_u64, |sum, range| {
            let overhead = if multipart {
                prefix(range).len() as u64 + 2
            } else {
                0
            };
            sum.checked_add(range.end() - range.start() + 1)?
                .checked_add(overhead)
        })
        .and_then(|length| length.checked_add(if multipart { ending.len() as u64 } else { 0 }))
        .ok_or_else(|| ApiError::bad("Requested ranges are too large."))?;
    if partial {
        builder = builder.status(StatusCode::PARTIAL_CONTENT);
    }
    builder = builder.header(header::CONTENT_LENGTH, length).header(
        header::CONTENT_TYPE,
        if multipart {
            format!("multipart/byteranges; boundary={boundary}")
        } else {
            item.mime.clone()
        },
    );
    if partial && !multipart {
        let range = &ranges[0];
        builder = builder.header(
            header::CONTENT_RANGE,
            format!("bytes {}-{}/{}", range.start(), range.end(), item.size),
        );
    }
    if method == Method::HEAD {
        return Ok(builder.body(Body::empty()).unwrap());
    }
    let permit = peer
        .slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError::busy())?;
    let cancel = manager.state.read().await.session_cancel.clone();
    // Every request from one tap reports progress against the whole file.
    let request = request.filter(|_| !preview);
    let coverage = if request.is_some() || item.size == 0 {
        vec![Coverage {
            item: item.id,
            start: 0,
            end: item.size.saturating_sub(1),
            length: item.size,
            etag: etag.clone(),
        }]
    } else {
        ranges
            .iter()
            .map(|range| Coverage {
                item: item.id,
                start: *range.start(),
                end: *range.end(),
                length: item.size,
                etag: etag.clone(),
            })
            .collect()
    };
    let transfer = Arc::new(Transfer::new(
        &peer,
        std::slice::from_ref(&item),
        TransferPlan {
            request,
            name: item.name.clone(),
            total: Some(if request.is_some() { item.size } else { length }),
            preview,
            sources: vec![item.stamp.clone()],
            coverage,
            archive: false,
        },
        &cancel,
    ));
    let registered = manager
        .register(transfer, !partial)
        .await
        .map_err(|_| ApiError::busy())?;
    builder = builder.header("x-ufs-transfer-id", registered.0.id.to_string());
    let mut guard = TransferGuard::new(manager, registered, permit);
    let stream = async_stream::try_stream! {
        let mut buffer = vec![0_u8; CHUNK_SIZE];
        for range in ranges {
            if multipart {
                let part = format!("--{boundary}\r\nContent-Type: {}\r\nContent-Range: bytes {}-{}/{}\r\n\r\n", item.mime, range.start(), range.end(), item.size);
                guard.chunk(part.len(), &peer).await?;
                yield Bytes::from(part);
            }
            let seek = file.seek(std::io::SeekFrom::Start(*range.start())).await;
            guard.check(seek)?;
            let mut remaining = range.end() - range.start() + 1;
            while remaining > 0 {
                let count = (remaining as usize).min(CHUNK_SIZE);
                let cancel = guard.transfer.cancel.clone();
                let read = tokio::select! {
                    _ = cancel.cancelled() => Err(io::Error::new(io::ErrorKind::Interrupted, "Session stopped")),
                    result = file.read(&mut buffer[..count]) => result
                };
                let read = guard.check(read)?;
                if read == 0 { guard.check::<()>(Err(io::Error::new(io::ErrorKind::UnexpectedEof, "Source was truncated")))?; }
                guard.chunk(read, &peer).await?;
                guard.cover(range.end() + 1 - remaining, read as u64);
                remaining -= read as u64;
                yield Bytes::copy_from_slice(&buffer[..read]);
            }
            if multipart { guard.chunk(2, &peer).await?; yield Bytes::from_static(b"\r\n"); }
        }
        if multipart { guard.chunk(ending.len(), &peer).await?; yield Bytes::from(ending); }
        guard.done();
        drop(guard);
    };
    let stream: std::pin::Pin<
        Box<dyn futures_util::Stream<Item = Result<Bytes, io::Error>> + Send>,
    > = Box::pin(stream);
    builder
        .body(Body::from_stream(stream))
        .map_err(|error| ApiError::internal(io_error(error)))
}

pub fn insert_header(headers: &mut HeaderMap, name: &'static str, value: &'static str) {
    headers.insert(name, HeaderValue::from_static(value));
}
