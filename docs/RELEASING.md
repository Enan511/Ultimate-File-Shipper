# Release procedure

## Validate and build

1. Keep `package.json`, `src-tauri/Cargo.toml`, and `src-tauri/tauri.conf.json` versions aligned. Update the changelog.
2. Run the build, utility tests, engine tests, strict Rust checks, and browser tests described in [Contributing](../CONTRIBUTING.md).
3. Run `npm run desktop:build` on Windows. The launcher copies the NSIS installer into `artifacts/` and prints the native executable path. On GNU builds under paths containing spaces, that executable is in the per-project temporary Cargo cache.
4. Run the optional native smoke check against the built application. This uses owned temporary fixtures and, unless disabled, a public tunnel for synthetic content.

## Package assets

Publish the NSIS installer and a portable ZIP. The ZIP must contain `ultimate-file-shipper.exe`, `cloudflared.exe`, `WebView2Loader.dll` when required by the toolchain, `THIRD_PARTY_NOTICES.md`, and the bundled `licenses/` directory. Always copy from the same native build used by the installer. Do not publish a bare executable that depends on missing adjacent files.

Include `SHA256SUMS.txt` covering the installer, ZIP, and release notes. SHA-256 detects file mismatches; it does not replace code signing or establish publisher identity by itself. Signing is not configured for v0.1.0.

Create an annotated `v<version>` tag and a GitHub Release targeting its commit. GitHub supplies source ZIP/TAR downloads automatically. Upload the binary assets and checksums separately. Confirm the release's asset names, sizes, and digests after upload.

The pinned Cloudflare release and per-platform digests live in `scripts/tunnel-manifest.json`. Review upstream release data before changing them. `npm run prepare:tunnel` rejects upstream digest mismatches. Preserve upstream notices in distributed binaries.

## Release description

State supported OS/architecture, installation and portable instructions, meaningful features, checks run, and known limits. Distinguish local validation from CI results and avoid asserting an independent audit or cross-platform validation that has not been performed. Never attach session credentials, personal file paths, private-address screenshots, or synthetic test fixture folders.
