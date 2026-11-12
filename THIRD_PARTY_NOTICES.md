# Third-party notices

UFS bundles Cloudflare's `cloudflared` binary for optional internet sharing. The pinned version, upstream asset names, and SHA-256 digests are recorded in `scripts/tunnel-manifest.json` and verified by `scripts/prepare-tunnel.mjs`.

- Cloudflare cloudflared: [source and license](https://github.com/cloudflare/cloudflared), Apache-2.0. Distribution must preserve upstream notices and applicable dependency licenses.
- Inter: [source and license](https://github.com/rsms/inter), SIL Open Font License 1.1. Fontsource includes the font's license in the installed package.
- Lucide: [source and license](https://github.com/lucide-icons/lucide), ISC.
- Remaining JavaScript and Rust dependency versions are recorded in `package-lock.json` and `src-tauri/Cargo.lock`. Review their licenses as part of distributing a signed release.
- UFS icon originals were supplied by the requester and are preserved under `assets/`.
- The requested visual reference is [Crypto Dashboard Freebie by Syaqiya Aranya for Pleinhaus Design Bureau](https://dribbble.com/shots/21963130-Crypto-Dashboard-Freebie). The application UI is implemented in local components and styles.
