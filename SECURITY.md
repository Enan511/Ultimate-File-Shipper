# Security model

UFS is a download-only desktop server. Receivers cannot register local paths, upload files, or invoke Tauri commands through the HTTP API. Share only files you intend recipients to obtain.

## Trust boundaries

- The local dashboard is a privileged Tauri window with scoped capabilities. The receiver is a separate HTTP page with no desktop IPC capabilities.
- LAN mode binds the selected IPv4 adapter and uses HTTP. A PIN controls application access but does not encrypt LAN traffic. Use a trusted network.
- Global mode binds the origin to loopback and forwards through a managed Cloudflare HTTPS tunnel. Cloudflare terminates HTTPS; this is not end-to-end sender-to-receiver encryption.
- Quick Tunnels are temporary infrastructure without an uptime guarantee. This release is not a substitute for an operated, reviewed production hosting deployment.

## Access controls

PIN validation issues HMAC-SHA256 signed, HTTP-only, SameSite=Strict cookies with a 30-minute lifetime. The lifetime is extended while that session is watching or downloading. Global-mode cookies additionally use Secure. Session signing secrets are regenerated on server start. PIN comparison is constant-time. Authentication is limited per client IP and globally; request body sizes, peers, active transfers, archives, metadata, and history are bounded.

The receiver has a restrictive CSP, no-referrer policy, no-store responses, MIME sniffing protection, origin checks on POST, and host validation. Public file listings omit source paths. Cloudflare client-IP headers are trusted only for loopback tunnel requests using the advertised hostname.

**Play in app** creates a signed link that needs no cookie, because media players cannot sign in. It opens one movie, expires after 12 hours, is signed separately from session cookies, and stops working when the receiver locks its session or the server stops. Anyone who obtains the link can play that movie until then.

## Filesystem behavior

Everything with a video extension inside a chosen movie folder, or inside a folder shared through Add files, is available to unlocked receivers, including files added later. Choose folders accordingly.

Source paths are canonicalized by host actions; HTTP clients select opaque IDs rather than paths. Directory enumeration skips links and checked opens reject link replacements. Single-file metadata changes cause a conflict. Streaming uses bounded buffers. Deletion requires host opt-in, full transfer coverage, and a receiver saved-file receipt, followed by source checks. These checks are defensive, not filesystem isolation from a malicious local administrator or a guarantee against concurrent local modification. Keep shared sources stable, especially when deletion is armed.

## Known boundaries

Native browser download telemetry measures bytes offered to the HTTP transport, not proof of durable remote storage. The browser-native fallback requires an explicit receiver assertion before source cleanup. Dynamic ZIPs cannot resume; screen wake lock is unavailable on ordinary LAN HTTP. Device labels are User-Agent heuristics. Credentials and individually shared paths are not persisted by UFS (movie folder locations are), but OS/browser behavior and recipients' saved copies are outside its control.

Release binaries are unsigned. Verify SHA-256 checksums against the release assets before running a download. The bundled tunnel version and upstream digests are recorded in `scripts/tunnel-manifest.json`.

## Report a vulnerability

Use the repository's **Security → Report a vulnerability** if private reporting is available. If it is unavailable, open an issue requesting a private contact channel without including exploit details, credentials, personal paths, shared files, or live access URLs. No response-time commitment or independent security audit is claimed for this initial release.
