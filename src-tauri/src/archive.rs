use crate::{
    files::{self, ArchiveEntry, SharedItem},
    state::{Manager, Peer, Transfer, TransferPlan},
    streaming::{disposition, TransferGuard, CHUNK_SIZE},
};
use axum::{
    body::Body,
    http::{header, Method, Response},
};
use bytes::Bytes;
use std::{io, sync::Arc};
use tokio::io::AsyncReadExt;

async fn write_archive(
    writer: tokio::io::DuplexStream,
    entries: Vec<ArchiveEntry>,
    items: Vec<SharedItem>,
) -> anyhow::Result<()> {
    let mut zip = async_zip::base::write::ZipFileWriter::with_tokio(writer).force_zip64();
    let mut buffer = vec![0_u8; CHUNK_SIZE];
    for entry in entries {
        let options =
            async_zip::ZipEntryBuilder::new(entry.name.into(), async_zip::Compression::Stored)
                .uncompressed_size(entry.stamp.size);
        if entry.stamp.is_directory {
            zip.write_entry_whole(options, &[]).await?;
            continue;
        }
        let root = items
            .iter()
            .filter(|item| entry.stamp.path.starts_with(&item.source_path))
            .max_by_key(|item| item.source_path.components().count())
            .ok_or_else(|| io::Error::other("Source escaped its root"))?;
        let mut source = files::open_checked(&entry.stamp, &root.source_path).await?;
        let mut output = zip.write_entry_stream(options).await?;
        let mut remaining = entry.stamp.size;
        while remaining > 0 {
            let count = (remaining as usize).min(CHUNK_SIZE);
            let count = source.read(&mut buffer[..count]).await?;
            if count == 0 {
                return Err(
                    io::Error::new(io::ErrorKind::UnexpectedEof, "Source was truncated").into(),
                );
            }
            futures_util::io::AsyncWriteExt::write_all(&mut output, &buffer[..count]).await?;
            remaining -= count as u64;
        }
        output.close().await?;
    }
    zip.close().await?;
    Ok(())
}

pub async fn response(
    manager: Manager,
    peer: Peer,
    items: Vec<SharedItem>,
    method: Method,
    request: Option<uuid::Uuid>,
) -> Result<Response<Body>, crate::server::ApiError> {
    use crate::server::ApiError;
    if items.is_empty() {
        return Err(ApiError::bad("There are no shared files yet."));
    }
    let name = if items.len() == 1 {
        format!("{}.zip", items[0].name)
    } else {
        "Ultimate File Shipper.zip".into()
    };
    let mut response = Response::builder()
        .header(header::CONTENT_TYPE, "application/zip")
        .header(header::CONTENT_DISPOSITION, disposition(&name, false))
        .header(header::ACCEPT_RANGES, "none");
    // Dynamically generated ZIPs have no stable byte offsets or Content-Length.
    if method == Method::HEAD {
        return Ok(response.body(Body::empty()).unwrap());
    }
    let archive_permit = manager
        .archive_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError::busy())?;
    let permit = peer
        .slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError::busy())?;
    let copy = items.clone();
    let entries = tokio::task::spawn_blocking(move || files::archive_entries(&copy))
        .await
        .map_err(ApiError::internal)?
        .map_err(|_| {
            ApiError::conflict(
                "A source folder is unavailable or exceeds the archive safety limit.",
            )
        })?;
    let cancel = manager.state.read().await.session_cancel.clone();
    let transfer = Arc::new(Transfer::new(
        &peer,
        &items,
        TransferPlan {
            request,
            name,
            total: None,
            preview: false,
            sources: entries.iter().map(|entry| entry.stamp.clone()).collect(),
            coverage: Vec::new(),
            archive: true,
        },
        &cancel,
    ));
    // ZIP streams have no offsets, so a repeated request always starts over.
    let registered = manager
        .register(transfer, true)
        .await
        .map_err(|_| ApiError::busy())?;
    response = response.header("x-ufs-transfer-id", registered.0.id.to_string());
    // The producer is backpressured by this 256 KiB pipe. No temporary ZIP exists.
    let (mut reader, writer) = tokio::io::duplex(CHUNK_SIZE * 4);
    let producer = tokio::spawn(write_archive(writer, entries, items));
    let mut guard = TransferGuard::new(manager, registered, permit);
    guard.archive_permit = Some(archive_permit);
    guard.producer = Some(producer.abort_handle());
    let stream = async_stream::try_stream! {
        let mut buffer = vec![0_u8; CHUNK_SIZE];
        loop {
            let cancel = guard.transfer.cancel.clone();
            let read = tokio::select! {
                _ = cancel.cancelled() => Err(io::Error::new(io::ErrorKind::Interrupted, "Transfer cancelled")),
                result = reader.read(&mut buffer) => result
            };
            let count = guard.check(read)?;
            if count == 0 { break; }
            guard.chunk(count, &peer).await?;
            yield Bytes::copy_from_slice(&buffer[..count]);
        }
        let result = producer.await.map_err(io::Error::other).and_then(|result| result.map_err(io::Error::other));
        guard.check(result)?;
        guard.producer = None;
        guard.done();
        drop(guard);
    };
    let stream: std::pin::Pin<
        Box<dyn futures_util::Stream<Item = Result<Bytes, io::Error>> + Send>,
    > = Box::pin(stream);
    response
        .body(Body::from_stream(stream))
        .map_err(ApiError::internal)
}
