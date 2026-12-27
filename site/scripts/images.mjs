// Turns the raw pictures written by the Rust `site_images` test into PNG files.
import {mkdir, readdir, readFile, writeFile, copyFile} from 'node:fs/promises';
import {deflateSync, crc32} from 'node:zlib';
import {fileURLToPath} from 'node:url';
import path from 'node:path';

const from = process.argv[2];
if (!from) throw Error('Usage: node scripts/images.mjs <dossier des .bgra>');
const to = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../public/app');
await mkdir(to, {recursive: true});

function chunk(type, data) {
  const body = Buffer.concat([Buffer.from(type, 'ascii'), data]);
  const out = Buffer.alloc(body.length + 8);
  out.writeUInt32BE(data.length, 0);
  body.copy(out, 4);
  out.writeUInt32BE(crc32(body), body.length + 4);
  return out;
}

for (const name of await readdir(from)) {
  if (!name.endsWith('.bgra')) continue;
  const raw = await readFile(path.join(from, name));
  const width = raw.readInt32LE(0), height = raw.readInt32LE(4);
  // One filter byte per line, then straight (not premultiplied) RGBA.
  const lines = Buffer.alloc((width * 4 + 1) * height);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = 8 + (y * width + x) * 4, o = y * (width * 4 + 1) + 1 + x * 4;
      const alpha = raw[i + 3];
      for (let c = 0; c < 3; c++) lines[o + c] = alpha ? Math.min(255, Math.round(raw[i + 2 - c] * 255 / alpha)) : 0;
      lines[o + 3] = alpha;
    }
  }
  // The full-screen pictures are opaque: GDI text leaves no alpha there.
  if (width >= 1000) for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) {
    const i = 8 + (y * width + x) * 4, o = y * (width * 4 + 1) + 1 + x * 4;
    for (let c = 0; c < 3; c++) lines[o + c] = raw[i + 2 - c];
    lines[o + 3] = 255;
  }
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.set([8, 6, 0, 0, 0], 8);
  const png = Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', header),
    chunk('IDAT', deflateSync(lines, {level: 9})), chunk('IEND', Buffer.alloc(0))]);
  await writeFile(path.join(to, name.replace('.bgra', '.png')), png);
  console.log(name.replace('.bgra', '.png'), width + 'x' + height, png.length);
}
// The dark menu is a capture of the running application.
await copyFile(path.resolve(to, '../../../artifacts/dark-menu/menu-sombre.png'), path.join(to, 'menu.png')).catch(() => console.log('menu.png absent: capture non refaite'));
