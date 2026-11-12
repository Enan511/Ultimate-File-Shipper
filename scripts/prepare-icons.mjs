import sharp from 'sharp';
import { execFileSync } from 'node:child_process';
import { mkdir } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { join } from 'node:path';

const root = fileURLToPath(new URL('..', import.meta.url));
await mkdir(join(root, 'public'), { recursive: true });
const source = join(root, 'assets/official-icon.jpg');
await sharp(source).resize(1024, 1024).png().toFile(join(root, 'assets/official-icon.png'));
await sharp(source).resize(128, 128).png().toFile(join(root, 'public/brand.png'));
execFileSync(
  process.execPath,
  [
    join(root, 'node_modules/@tauri-apps/cli/tauri.js'),
    'icon',
    join(root, 'assets/official-icon.png'),
    '--output',
    join(root, 'src-tauri/icons'),
  ],
  { stdio: 'inherit', windowsHide: true },
);
