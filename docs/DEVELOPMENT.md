# Ultimate File Shipper

A Tauri v2 desktop file-sharing server with a Rust/Axum engine, a React dashboard, and an embedded mobile receiver. Files are streamed directly from their original paths. No staging directory, copied payloads, or temporary ZIPs.

The interface uses the requested `#0B0E14`, `#00F59B`, and `#4F46E5` palette, translucent panels, locally bundled Inter, Lucide icons, and reduced-motion-aware Framer Motion transitions. Its visual direction follows the supplied [Crypto Dashboard reference](https://dribbble.com/shots/21963130-Crypto-Dashboard-Freebie). The window, installer, tray, and dashboard use the supplied official UFS icon.

## 1. Install and run

Windows is the configured desktop packaging target. Install a current stable Rust toolchain, Node.js 24 LTS (or a compatible current Node.js release), and [Tauri's Windows prerequisites](https://v2.tauri.app/start/prerequisites/). Microsoft C++ Build Tools and the MSVC Rust toolchain are recommended; the build launcher also supports an existing MinGW/GNU toolchain. WebView2 is required to run the desktop window.

```powershell
cd Ultimate-File-Shipper
npm ci
npm run desktop
```

The first desktop launch downloads the **pinned, SHA-256-verified Cloudflare tunnel binary** into `src-tauri/binaries`. It is bundled with the application; the installed app does not need a separate `cloudflared` installation or a Cloudflare account. Subsequent preparation verifies the cached binary. Your source files are unrelated to this build-tool cache.

The launcher handles a GNU `windres` quoting problem with spaces in project paths by selecting a per-project system-temp Cargo cache. You can override this with `CARGO_TARGET_DIR`. The sources stay in this directory.

For a browser-only **interface preview**:

```powershell
npm run dev
```

Open `http://127.0.0.1:1420`. The preview is explicitly labelled; sharing and filesystem actions require the desktop app. Telemetry is never fabricated.

## 2. Use UFS

1. Drop files/folders onto the window, choose them with the native picker, or paste one absolute path per line. `Ctrl+K` opens Quick Add. Adding files never copies or moves them.
2. Open **Connection options** and select **Local** for the same LAN or **Global** for a temporary public HTTPS tunnel. The OS route selects the preferred active IPv4 adapter; the dropdown overrides it. Loopback and APIPA adapters are excluded from LAN selection.
3. Start the server. Port 8080 is preferred; if busy, UFS binds an available port and advertises the actual address.
4. Open **Share this session**. The standard link and QR ask the receiver for the session PIN. **Copy link with PIN** puts the credential in `#pin=…` for trusted recipients. The receiver removes the fragment immediately, before making authentication requests.
5. The receiver unlocks the mobile page, previews media, and downloads individual files or all files as a streamed ZIP. No receiver can upload files or invoke desktop commands.
6. Stop the server to revoke the session. By default, closing the window keeps it in the tray. The tray provides **Show Dashboard**, **Stop Server**, and **Quit**.

Network, PIN, and expiry settings require stopping the server. Desktop preferences, auto-stop, and the aggregate per-client bandwidth cap can be changed during a session. Session credentials and individually shared paths are not persisted. Preferences and movie folder locations are stored in the app's configuration directory (`settings.json` and `library.json`).

## 3. Build the installer

```powershell
npm run desktop:build
```

The Windows NSIS installer is copied to `artifacts/`, and `artifacts/current/` receives a copy that runs without installing. It contains the desktop executable, embedded receiver assets, app icons, and the verified tunnel sidecar. No code-signing certificate is configured; signing is a separate distribution step with your own certificate.

To regenerate the committed icon set from the supplied JPG:

```powershell
npm run prepare:icons
```

The originals are preserved in `assets/official-icon.jpg` and `assets/official-vector.svg`. The runtime window and tray icon come from Tauri's generated default icon, rather than a machine-specific external path.

## 4. Backend walkthrough

| File                         | Responsibility                                                                                                                |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `src-tauri/Cargo.toml`       | Tauri v2, Axum, Tokio multi-thread runtime, async_zip, authentication, desktop integrations, headless test feature            |
| `src-tauri/tauri.conf.json`  | Window, CSP, capabilities, generated official icons, sidecar, NSIS packaging                                                  |
| `src-tauri/src/state.rs`     | Shared `Arc<RwLock<AppState>>`, session state, peers, rolling telemetry, rate limiter, receipts, bounded history, preferences |
| `src-tauri/src/server.rs`    | Listener lifecycle, interface selection, routes, security middleware, authentication, expiry, graceful shutdown               |
| `src-tauri/src/auth.rs`      | Constant-time PIN verification, HMAC-SHA256 signed 30-minute cookies, attempt limits, device classification                   |
| `src-tauri/src/range.rs`     | 64-bit byte-range parsing, suffix/open ranges, overlap coalescing, unsatisfiable requests                                     |
| `src-tauri/src/streaming.rs` | 64 KiB async reads, multipart ranges, HTTP validators, HEAD, byte counting, cancellation, transfer finalization               |
| `src-tauri/src/archive.rs`   | ZIP64 producer, async_zip entry streams, 256 KiB backpressure pipe, producer error propagation                                |
| `src-tauri/src/files.rs`     | Canonical source registration, metadata-only manifests, symlink checks, safe archive names, guarded source cleanup            |
| `src-tauri/src/library.rs`   | Movie folders: persistence, bounded scanning, stable opaque ids, and video type detection                                     |
| `src-tauri/src/tunnel.rs`    | Managed sidecar process, isolated temporary tunnel configuration, HTTPS URL discovery, timeout and shutdown                   |
| `src-tauri/src/desktop.rs`   | Tauri commands/events, tray, notifications, close behavior, opt-in background clipboard path offers                           |

File downloads support single and multipart `206` responses, suffix/open-ended ranges, `416` with `Content-Range`, strong ETags, `If-Range`, conditional requests, and HEAD without starting a transfer. At most 16 requested ranges are accepted before falling back to a normal response. Reads use a fixed 64 KiB buffer, independent of file size.

Movie folders are scanned for video extensions only, up to 64 folders, 20,000 movies, and 500,000 visited entries. A receiver request starts a new scan when the last one is over 20 seconds old, and the list is only resent when its version changes. Movies go through the same checked-open and range code as shared files. Media players cannot use the session cookie, so `POST /api/library/{id}/link` signs a separate link for one movie.

Directories and Download All use a **Stored ZIP64** stream for low CPU overhead and broad ZIP compatibility. Only archive metadata is held in memory. A 256 KiB duplex pipe backpressures the producer; cancelling the response aborts it. A producer error aborts the HTTP body instead of silently returning a truncated successful ZIP.

Archive work is limited to two concurrent producers, 100,000 entries and 32 MiB of manifest metadata per archive. Retained transfer source metadata has a 64 MiB admission budget. The server also bounds concurrent responses, per-client responses, peers, shared roots, authentication attempts, and history. These limits bound resource use without imposing a payload-size limit on individual files.

## 5. Frontend walkthrough

| File                                          | Responsibility                                                                                                             |
| --------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `src/App.tsx`                                 | Navigation, desktop event subscriptions, native drop, commands, add/share/delete dialogs, clipboard offers, sound feedback |
| `src/components/ServerPanel.tsx`              | Primary start/stop and share controls with expandable network options                                                      |
| `src/comfortable.css`                         | Readable desktop typography, larger controls, generous spacing, full-width shared library, and responsive layout           |
| `src/motion.css`, `src/components/motion.tsx` | Micro-interactions, rolling counters, icon swaps; disabled by reduced-motion preferences                                   |
| `src/components/BandwidthChart.tsx`           | Actual rolling bandwidth samples and a truthful idle state                                                                 |
| `src/components/FilesTable.tsx`               | Source paths, file types/sizes, folder ZIP labels, search, sharing, remove and source-preservation controls                |
| `src/components/MoviesView.tsx`               | Movie folder selection, status, and removal                                                                                |
| `src/components/TransfersView.tsx`            | Live meters, rolling speed, ETA, cancellation, completed/cancelled/failed history                                          |
| `src/components/SettingsView.tsx`             | Network, PIN/password, expiry, auto-stop, per-client cap, tray, notifications, sound, clipboard preferences                |
| `src/components/ui.tsx`                       | Accessible native-dialog wrapper, switches, file icons, toasts                                                             |
| `src/lib/bridge.ts`                           | Typed IPC boundary, native clipboard writes, optional delivery chime                                                       |
| `src-tauri/web/`                              | Entire embedded receiver: lock screen, file list, native downloads, direct-to-disk streams, preview, receipts, wake lock   |

The dashboard receives Tauri telemetry events every 500 ms. Receiver activity uses authenticated polling, which works through Quick Tunnels without SSE. User-controlled names and paths are rendered as text, never HTML.

## Source deletion and download receipts

Deletion is **off by default**. Each item requires a host confirmation showing the original path and typing `DELETE` before it can be armed.

A drained HTTP response proves that bytes were offered to the transport, not that the receiver saved a complete file. UFS therefore requires both full byte coverage and an authenticated **saved-file receipt** before deleting anything:

- In browsers supporting File System Access, download chunks are written directly to the chosen destination, with exact local progress. A receipt is sent only after the writable file closes successfully.
- Other browsers use their native download manager, which supports large files and individual-file resume without buffering the whole file in the page. The receiver must check Downloads and explicitly select **I saved this download** if source deletion is enabled.
- The page tags each tap with a `request` id. Browsers may split one download into parallel ranges or restart it, so requests with the same id form one transfer. Overlapping bytes count once, and a restart from byte zero discards earlier coverage. Requests without an id are tracked individually.
- Partial ranges are merged by peer, item, and ETag. Repeating the same range cannot manufacture full coverage. Media previews do not count toward deletion or auto-stop.
- Before deletion, original paths and file size/modification snapshots are rechecked. Changed sources are retained. Directory cleanup deletes only downloaded, unchanged manifest entries and uses non-recursive directory removal; newly added files survive.
- An original is retained while another transfer uses that item. Auto-stop waits for the saved-file receipt when deletion is armed.

Do not edit or replace shared files while transferring. Changed single-file sources return a conflict and need to be removed and added again. Local filesystem checks are defensive checks, not isolation from a malicious local administrator.

## Network and browser boundaries

- **LAN uses HTTP** on the selected interface. Use a trusted private network; a PIN does not encrypt LAN traffic. Global mode uses HTTPS to Cloudflare's edge and a loopback-only local origin. This is not end-to-end encryption from sender to receiver.
- Cloudflare Quick Tunnels are temporary and have no uptime guarantee. Their hostname changes each session. A new hostname can need about a minute to propagate through DNS. UFS waits for the tunnel's first registered connection before reporting it connected. For stable production internet hosting, use an operated, named tunnel and a reviewed deployment; see [Cloudflare's Quick Tunnel limits](https://developers.cloudflare.com/tunnel/get-started/quick-tunnels/).
- On-the-fly ZIPs have no stable length or byte offsets, so ZIP downloads cannot resume. Individual files can. ZIP progress reports bytes sent, with an unknown final archive size.
- Screen Wake Lock needs a supporting browser and a secure context. It is unavailable on ordinary LAN HTTP URLs; the receiver explains this and disables the toggle. UFS reacquires the lock when the page becomes visible during a transfer.
- Browsers without File System Access retain their native download manager. The page displays host-side sent-byte telemetry, while the browser reports saving status. UFS never falls back to a multi-gigabyte in-page Blob.
- User-Agent device names are heuristic. Peers count as connected while polling or recently active. History and total-byte metrics are in-memory for the app's current run.
- Clipboard watching is opt-in, runs only while the window is hidden/minimized, and recognizes copied absolute **text paths**. It offers an Add action; it never silently shares clipboard content.
- The Windows installer and Windows engine are the configured targets. Other platforms need their Tauri prerequisites and an appropriate bundle-target override; they have not been validated here.

## Verify

```powershell
npm run build
npm test
npm run test:rust
npm run check:rust
npx playwright install chromium
npm run test:e2e
npm audit
```

The Rust suite exercises signed-token tampering, PIN limits, protected endpoints, source-path privacy, byte ranges and multipart bodies, conditional requests, ZIP integrity/empty directories, bounded chunks, cancellation, resumed coverage, receipt-gated deletion, changed-source preservation, cross-origin requests, and host validation. Destructive tests use owned temporary fixtures only.

Browser tests start the real headless Rust engine with synthetic temporary fixtures. They exercise desktop navigation/dialogs, mobile PIN entry, media preview, native file/ZIP downloads, live progress, fragment-only smart PIN links, and HTTP resume. Screenshots are written to `artifacts/`.

An optional `npm run test:native` smoke test drives the actual built Windows app via a temporary local WebView2 debugging port. It uses owned synthetic files, tests LAN sharing and receipt-gated fixture deletion, starts a public HTTPS tunnel for a synthetic image, and restores preferences and removes shares afterward. Run it after `npm run desktop:build`; set `UFS_SMOKE_GLOBAL=0` to skip the external tunnel check. It uses its own settings folder (`UFS_CONFIG_DIR`) and browser profile, so an app that is in use is not affected.

A headless engine is also available for diagnostics:

```powershell
$env:UFS_PIN = '629184'
cargo run --manifest-path src-tauri/Cargo.toml --no-default-features --bin ufs-server -- --bind 127.0.0.1 --port 8080 'D:\path\to\a\file'
```

Add `--library 'D:\Movies'` to share a movie folder, and `--global` for the bundled tunnel. No files are shared by default. `Ctrl+C` stops the listener. Do not put real session passwords on command lines or in shared logs.
