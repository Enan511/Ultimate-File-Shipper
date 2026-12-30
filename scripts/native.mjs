import { spawn, execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cp, mkdir, readdir, copyFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const args = process.argv.slice(2);
const mode = args[0];
const env = { ...process.env };
const host = execFileSync('rustc', ['-vV'], { encoding: 'utf8', windowsHide: true })
  .match(/^host: (.+)$/m)?.[1]
  .trim();
// GNU windres misquotes include paths containing spaces. Keep its build output
// in a per-project system-temp cache; all application sources remain in place.
if (
  !env.CARGO_TARGET_DIR &&
  process.platform === 'win32' &&
  host?.endsWith('-gnu') &&
  root.includes(' ')
) {
  env.CARGO_TARGET_DIR = join(
    tmpdir(),
    `ufs-native-${createHash('sha256').update(root).digest('hex').slice(0, 12)}`,
  );
}
if (mode === 'dev' || mode === 'build') {
  execFileSync(process.execPath, [join(root, 'scripts/prepare-tunnel.mjs')], {
    stdio: 'inherit',
    env,
    windowsHide: true,
  });
}
const cargoMode = ['check', 'clippy'].includes(mode);
const executable = cargoMode ? 'cargo' : process.execPath;
const commandArgs = cargoMode
  ? [
      mode,
      '--manifest-path',
      join(root, 'src-tauri/Cargo.toml'),
      '--all-targets',
      ...(mode === 'clippy' ? ['--', '-D', 'warnings'] : []),
      ...args.slice(1),
    ]
  : [join(root, 'node_modules/@tauri-apps/cli/tauri.js'), ...args];
const child = spawn(executable, commandArgs, {
  cwd: root,
  env,
  stdio: 'inherit',
  windowsHide: true,
});
child.on('error', (error) => {
  console.error(error.message);
  process.exitCode = 1;
});
child.on('exit', async (code) => {
  if (code === 0 && mode === 'build' && process.platform === 'win32') {
    const targetDir = env.CARGO_TARGET_DIR
      ? resolve(root, env.CARGO_TARGET_DIR)
      : join(root, 'src-tauri/target');
    const bundles = join(targetDir, 'release/bundle/nsis');
    const output = join(root, 'artifacts');
    await mkdir(output, { recursive: true });
    for (const file of await readdir(bundles).catch(() => [])) {
      if (file.endsWith('.exe')) {
        await copyFile(join(bundles, file), join(output, file));
        console.log(`Installer: ${join(output, file)}`);
      }
    }
    await refreshCurrent(targetDir, output);
  }
  process.exitCode = code ?? 1;
});

// A shortcut to this folder always opens the newest build.
async function refreshCurrent(targetDir, output) {
  const current = join(output, 'current');
  try {
    await mkdir(current, { recursive: true });
    for (const file of ['cloudflared.exe', 'WebView2Loader.dll', 'ultimate-file-shipper.exe'])
      await copyFile(join(targetDir, 'release', file), join(current, file)).catch((error) => {
        // MSVC builds link the WebView2 loader statically.
        if (error.code !== 'ENOENT' || file !== 'WebView2Loader.dll') throw error;
      });
    await copyFile(join(root, 'THIRD_PARTY_NOTICES.md'), join(current, 'THIRD_PARTY_NOTICES.md'));
    await cp(join(root, 'assets/licenses'), join(current, 'licenses'), { recursive: true });
    console.log(`Run without installing: ${join(current, 'ultimate-file-shipper.exe')}`);
  } catch (error) {
    console.warn(`Could not update ${current}. Quit the app and build again. ${error.message}`);
  }
}
