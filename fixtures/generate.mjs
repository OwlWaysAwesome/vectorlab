import { PNG } from "pngjs";
import { mkdir, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(fileURLToPath(import.meta.url));
const projectRoot = dirname(root);
await mkdir(root, { recursive: true });

function raster(name, width, height, pixel) {
  const png = new PNG({ width, height });
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const [r, g, b, a] = pixel(x, y);
      const i = (y * width + x) * 4;
      png.data[i] = r; png.data[i + 1] = g; png.data[i + 2] = b; png.data[i + 3] = a;
    }
  }
  return writeFile(join(root, name), PNG.sync.write(png));
}

function coverageCircle(x, y, cx, cy, radius) {
  let hits = 0;
  const samples = 4;
  for (let sy = 0; sy < samples; sy++) for (let sx = 0; sx < samples; sx++) {
    const px = x + (sx + .5) / samples;
    const py = y + (sy + .5) / samples;
    if ((px - cx) ** 2 + (py - cy) ** 2 <= radius ** 2) hits++;
  }
  return Math.round(255 * hits / (samples * samples));
}

await Promise.all([
  raster("circle-transparent.png", 128, 128, (x, y) => [18, 20, 22, coverageCircle(x, y, 64, 64, 40)]),
  raster("rounded-rectangle.png", 160, 112, (x, y) => {
    const dx = Math.max(24 - x, 0, x - 135), dy = Math.max(22 - y, 0, y - 89);
    const inside = dx * dx + dy * dy <= 15 * 15;
    return inside ? [38, 96, 201, 255] : [0, 0, 0, 0];
  }),
  raster("two-color-regions.png", 160, 120, (x, y) => {
    const inside = x > 20 && x < 140 && y > 20 && y < 100;
    if (!inside) return [0, 0, 0, 0];
    return x < 80 ? [235, 74, 82, 255] : [255, 190, 54, 255];
  }),
]);

const iconDirectory = join(projectRoot, "src-tauri", "icons");
await mkdir(iconDirectory, { recursive: true });
const icon = new PNG({ width: 512, height: 512 });
for (let y = 0; y < 512; y++) {
  for (let x = 0; x < 512; x++) {
    const i = (y * 512 + x) * 4;
    const background = 24;
    icon.data[i] = background; icon.data[i + 1] = background + 2; icon.data[i + 2] = background + 4; icon.data[i + 3] = 255;
    const dx = Math.abs(x - 256), dy = Math.abs(y - 256);
    const diamond = Math.abs(dx + dy - 144) < 12;
    const leftNode = (x - 110) ** 2 + (y - 256) ** 2 < 30 ** 2;
    const rightNode = (x - 402) ** 2 + (y - 256) ** 2 < 25 ** 2;
    const bottomNode = (x - 256) ** 2 + (y - 402) ** 2 < 25 ** 2;
    if (diamond || leftNode || rightNode || bottomNode) {
      icon.data[i] = 118; icon.data[i + 1] = 169; icon.data[i + 2] = 255;
    }
  }
}
await writeFile(join(iconDirectory, "icon.png"), PNG.sync.write(icon));

console.log("Generated 3 raster fixtures and the native app icon");
