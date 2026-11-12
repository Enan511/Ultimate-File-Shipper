# Changelog

## 0.1.0 — Initial release

- Windows Tauri v2 desktop app with the official UFS icon, tray controls, notifications, and optional delivery sound.
- Readable dark dashboard with larger controls, a shared-file library spanning the dashboard, and expandable connection settings.
- Direct-source Axum/Tokio downloads with 64 KiB reads, HTTP byte ranges, signed receiver sessions, and bounded telemetry.
- On-the-fly folder and multi-item ZIP64 streaming with backpressure and no staged payloads.
- LAN interface selection and a bundled, checksum-verified Cloudflare Quick Tunnel helper.
- Mobile receiver with PIN entry, fragment-based smart links, media previews, browser downloads, and supported direct-to-disk saving.
- Opt-in receipt-gated source deletion, session expiry/auto-stop, per-client bandwidth caps, and clipboard text-path offers.
- Unit, engine integration, browser, and native smoke checks.

### Initial limitations

Windows x64 packaging is validated; other desktop platforms are not. The installer is unsigned. LAN transfers use HTTP. Dynamic ZIPs cannot resume. Global links depend on temporary Quick Tunnel infrastructure and DNS propagation. See the user and security guides for browser and source-deletion boundaries.
