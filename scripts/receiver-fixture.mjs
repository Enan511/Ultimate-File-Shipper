import { spawn, execFileSync } from 'node:child_process';
import { mkdtemp, mkdir, readFile, writeFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve, sep, basename } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
execFileSync(
  'cargo',
  [
    'build',
    '--manifest-path',
    join(root, 'src-tauri/Cargo.toml'),
    '--no-default-features',
    '--bin',
    'ufs-server',
  ],
  { cwd: root, stdio: 'inherit', windowsHide: true },
);
const fixture = await mkdtemp(join(tmpdir(), 'ufs-browser-fixture-'));
const notes = join(fixture, 'Delivery notes.txt'),
  picture = join(fixture, 'Preview.png'),
  film = join(fixture, 'Holiday film.bin'),
  project = join(fixture, 'Project files'),
  movies = join(fixture, 'Movies'),
  series = join(fixture, 'Series');
await mkdir(join(project, 'empty'), { recursive: true });
await writeFile(notes, 'A direct delivery from Ultimate File Shipper.\n');
// Large enough for Chromium to split into parallel range requests.
await writeFile(film, Buffer.alloc(48 * 1024 * 1024, 7));
await writeFile(join(project, 'blueprint.txt'), 'Original paths. No staging folder.\n');
await mkdir(join(movies, 'Trilogy'), { recursive: true });
await mkdir(series);
const clip = await readFile(join(root, 'tests/fixtures/clip.webm'));
await writeFile(join(movies, 'Sunrise (2020).webm'), clip);
await writeFile(join(movies, 'Trilogy', 'Harbor 2.webm'), clip);
await writeFile(join(movies, 'Trilogy', 'Harbor 10.webm'), clip);
await writeFile(join(movies, 'Old Tape.avi'), Buffer.alloc(200_000, 3));
await writeFile(join(movies, 'notes.txt'), 'Not a movie.\n');
for (let episode = 1; episode <= 70; episode++)
  await writeFile(join(series, `Episode ${episode}.webm`), clip);
await writeFile(
  picture,
  Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a9V0AAAAASUVORK5CYII=',
    'base64',
  ),
);
const target = process.env.CARGO_TARGET_DIR
  ? resolve(root, process.env.CARGO_TARGET_DIR)
  : join(root, 'src-tauri/target');
const child = spawn(
  join(target, 'debug', process.platform === 'win32' ? 'ufs-server.exe' : 'ufs-server'),
  ['--port', '18941', '--library', movies, '--library', series, notes, picture, project, film],
  { cwd: root, env: { ...process.env, UFS_PIN: '629184' }, stdio: 'inherit', windowsHide: true },
);
let cleaning = false;
async function cleanup() {
  if (cleaning) return;
  cleaning = true;
  child.kill();
  const absolute = resolve(fixture),
    parent = resolve(tmpdir());
  if (absolute.startsWith(parent + sep) && basename(absolute).startsWith('ufs-browser-fixture-'))
    await rm(absolute, { recursive: true, force: true });
}
process.on('SIGINT', () => {
  void cleanup().then(() => process.exit(0));
});
process.on('SIGTERM', () => {
  void cleanup().then(() => process.exit(0));
});
child.on('exit', (code) => {
  void cleanup().then(() => {
    process.exitCode = code || 0;
  });
});
