// Playwright writes full-colour PNGs. Turn new ones into palette PNGs through libimagequant (what pngquant
// uses): about a quarter of the size, and flat UI colours stay exact.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import sharp from 'sharp';

const out = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../../docs/mocks');

export default async function compress() {
  for (const name of fs.readdirSync(out, { recursive: true, encoding: 'utf8' })) {
    if (!name.endsWith('.png')) continue;
    const file = path.join(out, name);
    const png = fs.readFileSync(file);
    // Byte 25 of a PNG is its colour type; 3 means it already has a palette.
    if (png[25] === 3) continue;
    fs.writeFileSync(file, await sharp(png).png({ palette: true, quality: 90, effort: 10, compressionLevel: 9 }).toBuffer());
  }
}
