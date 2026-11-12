# Contributing

See [Development](docs/DEVELOPMENT.md) for prerequisites and module details. Windows is the validated desktop packaging target; other platforms require their Tauri dependencies and bundle configuration.

1. Fork or create a branch from `main`.
2. Run `npm ci`, then `npm run desktop` for native development or `npm run dev` for an explicitly limited browser preview.
3. Preserve direct-source streaming, bounded memory, authenticated downloads, and receipt-gated source deletion. Never stage user content or buffer entire large downloads.
4. Keep working text readable and advanced controls grouped. Honor reduced motion and keyboard access.
5. Run checks appropriate to your changes:

```powershell
npm run build
npm test
npm run test:rust
npm run check:rust
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
npx playwright install chromium
npm run test:e2e
```

Prepare the tunnel with `npm run prepare:tunnel` before native checks on a fresh checkout. `npm run desktop` and the release build prepare it automatically. Keep lockfiles committed. Do not commit `node_modules`, Rust targets, build caches, `.env` files, generated binaries, or personal test data. Release binaries belong in GitHub Releases.

The optional `npm run test:native` starts the built app using temporary synthetic fixtures. By default it also starts a public tunnel for synthetic test content. Set `UFS_SMOKE_GLOBAL=0` to skip that external integration. Do not run it against an instance containing real shares.

Pull requests should explain the user-visible behavior, validation, and any security or platform limits. Do not report sensitive vulnerabilities in a public issue; see [Security](SECURITY.md). A first-party project license has not yet been selected.
