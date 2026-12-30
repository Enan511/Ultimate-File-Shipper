# Ultimate File Shipper

**Your files. Anywhere.** A Windows desktop file-sharing server built with Tauri v2, Rust, and React. Share directly from original paths with a browser on another device, without staging files or installing a receiver app.

[Download v0.1.0](https://github.com/Enan511/Ultimate-File-Shipper/releases/tag/v0.1.0) · [User guide](docs/USER_GUIDE.md) · [Development](docs/DEVELOPMENT.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

![Dashboard interface preview, with no active shares](docs/images/dashboard.png)

## Download and launch

Get the **Windows x64 installer** from [Releases](https://github.com/Enan511/Ultimate-File-Shipper/releases). Run setup and launch UFS. For portable use, extract **all** contents of the portable ZIP and run `ultimate-file-shipper.exe`.

Keep the executable, WebView2 loader, tunnel helper, and notices together. Windows requires Microsoft Edge WebView2. This initial release is unsigned. SHA-256 checksums accompany the release assets.

## Start sharing

1. Add files or folders using drag-and-drop, the native picker, or pasted absolute paths. `Ctrl+K` opens Quick Add. Originals stay in place.
2. Open **Connection options** and select Local Wi-Fi or Global internet sharing.
3. Start the server and open **Share this session**. Send the link and PIN or show the QR code.
4. Receivers unlock the browser page, preview media, and download individual files or a streamed ZIP.
5. Stop the server to revoke the session. Closing normally minimizes the app to the system tray.

Standard links ask for a PIN. Optional smart links include it in the URL fragment for trusted recipients.

## Stream your movies

1. Open **Movies**, choose your movie folders, and start the server.
2. Open the sharing link on a phone, tablet, TV browser, or computer and enter the PIN.
3. Search or browse, then tap **Stream** or **Download**. Use **Play in app** to copy a link or open the movie in a video player, for example when the browser cannot play its format.

UFS sends original files and does not convert them. Browsers usually play MP4 and WebM; many MKV, AVI, and WMV files need VLC on the receiving device.

## Features

| Sharing engine                                   | Desktop and receiver                             |
| ------------------------------------------------ | ------------------------------------------------ |
| Direct-source streaming with 64 KiB reads        | Readable dark dashboard and native file drop     |
| Individual-file HTTP resume and multipart ranges | Live peers, bandwidth, ETA, and history          |
| Streamed folder and multi-item ZIP64 archives    | Mobile PIN screen and media preview              |
| Signed, HTTP-only receiver sessions              | QR codes and standard / smart links              |
| LAN adapter selection and bundled HTTPS tunnel   | Tray controls, notifications, and optional sound |
| Bandwidth caps, expiry, and auto-stop            | Supported direct-to-disk saving and wake lock    |
| Opt-in deletion after saved-file receipts        | Explicit clipboard text-path sharing offers      |

![Settings interface preview](docs/images/settings.png)

## Important behavior

- **LAN uses HTTP.** Use a trusted private network; a PIN does not encrypt LAN traffic.
- **Global mode uses Cloudflare Quick Tunnels.** Links are temporary, DNS may need about a minute, and the service has no uptime guarantee. HTTPS terminates at Cloudflare; this is not end-to-end encryption.
- **Individual files resume; dynamic ZIPs do not.** Streamed ZIPs have no stable final length or byte offsets.
- **Deletion is off by default.** It requires host confirmation, complete transfer coverage, and an authenticated saved-file receipt. Keep sources stable while sharing.
- **Browser features vary.** Wake lock needs a secure context. Browsers without File System Access use native Downloads; large files are never buffered into an in-page Blob.
- **Windows x64 is validated.** Other platforms need packaging changes and have not been validated.

See [the user guide](docs/USER_GUIDE.md) for usage/troubleshooting and [Security](SECURITY.md) for trust boundaries.

## Build from source

Install Node.js 24, Rust 1.99 or a later stable toolchain, and [Tauri's Windows prerequisites](https://v2.tauri.app/start/prerequisites/).

```powershell
git clone https://github.com/Enan511/Ultimate-File-Shipper.git
cd Ultimate-File-Shipper
npm ci
npm run desktop
```

The launcher downloads a pinned, SHA-256-verified tunnel helper on first use. No separate cloudflared installation or account is needed. It also handles GNU compiler build-cache paths containing spaces.

```powershell
npm run build
npm test
npm run test:rust
npm run prepare:tunnel
npm run check:rust
npx playwright install chromium
npm run test:e2e
npm run desktop:build
```

The installer is copied to `artifacts/`. `npm run dev` provides a labelled browser preview; real sharing requires the native app. The optional native smoke test uses synthetic fixtures and can create a temporary public tunnel; see Development before running it.

## Documentation

- [User guide and troubleshooting](docs/USER_GUIDE.md)
- [Development and architecture walkthrough](docs/DEVELOPMENT.md)
- [Security and reporting](SECURITY.md)
- [Contributing](CONTRIBUTING.md)
- [Release procedure](docs/RELEASING.md)
- [Changelog](CHANGELOG.md)
- [Third-party notices](THIRD_PARTY_NOTICES.md)

A first-party project license has not yet been selected. Bundled dependency notices are included separately.
