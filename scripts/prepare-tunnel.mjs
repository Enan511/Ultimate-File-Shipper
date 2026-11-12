import { createHash } from 'node:crypto';
import { readFile, writeFile, mkdir, rename, chmod, rm, mkdtemp } from 'node:fs/promises';
import { execFileSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { resolve, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const manifest = JSON.parse(await readFile(join(root, 'scripts/tunnel-manifest.json'), 'utf8'));
const target =
  process.env.TAURI_ENV_TARGET_TRIPLE ||
  process.env.CARGO_BUILD_TARGET ||
  execFileSync('rustc', ['-vV'], { encoding: 'utf8', windowsHide: true })
    .match(/^host: (.+)$/m)?.[1]
    .trim();
const spec = manifest.targets[target];
if (!spec)
  throw new Error(
    `No verified cloudflared binary for ${target}. Add a reviewed checksum to tunnel-manifest.json.`,
  );
const directory = resolve(root, 'src-tauri/binaries');
const output = join(directory, `cloudflared-${target}${target.includes('windows') ? '.exe' : ''}`);
const stamp = `${output}.sha256`;
const hash = (data) => createHash('sha256').update(data).digest('hex');
await mkdir(directory, { recursive: true });
try {
  const prior = JSON.parse(await readFile(stamp, 'utf8'));
  if (prior.upstream === spec.sha256 && hash(await readFile(output)) === prior.binary) {
    console.log(`Verified bundled cloudflared ${manifest.version} (${target})`);
    process.exit(0);
  }
} catch {
  /* Download missing or changed artifact. */
}
const url = `https://github.com/cloudflare/cloudflared/releases/download/${manifest.version}/${spec.asset}`;
console.log(`Preparing cloudflared ${manifest.version} for ${target}…`);
const response = await fetch(url, { signal: AbortSignal.timeout(180_000) });
if (!response.ok) throw new Error(`Tunnel download failed: HTTP ${response.status}`);
const bytes = Buffer.from(await response.arrayBuffer());
if (hash(bytes) !== spec.sha256)
  throw new Error('cloudflared checksum mismatch. Refusing to execute or bundle it.');
let binary = bytes;
if (spec.asset.endsWith('.tgz')) {
  const temporary = await mkdtemp(join(tmpdir(), 'ufs-tunnel-'));
  try {
    await writeFile(join(temporary, 'release.tgz'), bytes);
    execFileSync('tar', ['-xzf', join(temporary, 'release.tgz'), '-C', temporary, 'cloudflared'], {
      windowsHide: true,
    });
    binary = await readFile(join(temporary, 'cloudflared'));
  } finally {
    await rm(temporary, { recursive: true, force: true });
  }
}
await writeFile(`${output}.partial`, binary);
await rename(`${output}.partial`, output);
if (!target.includes('windows')) await chmod(output, 0o755);
await writeFile(stamp, JSON.stringify({ upstream: spec.sha256, binary: hash(binary) }));
console.log(`Bundled and verified ${spec.asset}`);
