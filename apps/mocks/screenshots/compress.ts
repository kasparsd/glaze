// Playwright writes full-colour PNGs. Shrink new ones in two steps: a palette through libimagequant (what pngquant
// uses), about a quarter of the size with flat UI colours kept exact, then a lossless pass through oxipng.
import { losslessCompressPng } from '@napi-rs/image';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import sharp from 'sharp';

const out = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../../docs/mocks');

export default async function compress() {
  const files = fs.readdirSync(out, { recursive: true, encoding: 'utf8' }).filter((f) => f.endsWith('.png'));
  await Promise.all(files.map(async (name) => {
    const file = path.join(out, name);
    const png = fs.readFileSync(file);
    // Byte 25 of a PNG is its colour type; 3 means it already has a palette.
    if (png[25] === 3) return;
    const palette = await sharp(png).png({ palette: true, quality: 90, effort: 10, compressionLevel: 9 }).toBuffer();
    fs.writeFileSync(file, await losslessCompressPng(palette));
  }));
}
