import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";

const outDir = path.resolve("src-tauri/icons");
fs.mkdirSync(outDir, { recursive: true });

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i];
    for (let k = 0; k < 8; k++) {
      c = (c >>> 1) ^ (c & 1 ? 0xedb88320 : 0);
    }
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const typeBuf = Buffer.from(type, "ascii");
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const crcInput = Buffer.concat([typeBuf, data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(crcInput), 0);
  return Buffer.concat([len, typeBuf, data, crc]);
}

function renderPixel(x, y, size) {
  const nx = (x + 0.5) / size - 0.5;
  const ny = (y + 0.5) / size - 0.5;
  const ax = Math.abs(nx);
  const ay = Math.abs(ny);

  // Rounded square squircle mask
  const box = 0.44;
  const rad = 0.14;
  const dx = Math.max(ax - (box - rad), 0);
  const dy = Math.max(ay - (box - rad), 0);
  const dist = Math.hypot(dx, dy) - rad;
  if (dist > 0.015) return [0, 0, 0, 0];

  const edgeAlpha = dist <= 0 ? 255 : Math.max(0, Math.min(255, Math.round((1 - dist / 0.015) * 255)));

  // Background gradient (#0E1019 -> #171B2B)
  const t = (nx + ny + 1) * 0.5;
  let r = Math.round(14 + t * 12);
  let g = Math.round(16 + t * 14);
  let b = Math.round(28 + t * 20);

  // Subtle indigo border
  if (dist > -0.025) {
    r = 99;
    g = 102;
    b = 241;
  }

  // Telemetry waveform + radar ring
  const radial = Math.hypot(nx, ny);
  if (Math.abs(radial - 0.25) < 0.026) {
    r = 99;
    g = 102;
    b = 241;
  }
  // Pulse bar inside ring
  if (ax < 0.20) {
    const wave =
      Math.abs(nx) < 0.05
        ? -0.14 * Math.cos((nx / 0.05) * Math.PI * 0.5)
        : Math.abs(nx) < 0.11
          ? 0.08 * Math.sin(((nx - 0.05) / 0.06) * Math.PI)
          : 0;
    if (Math.abs(ny - wave) < 0.026) {
      r = 52;
      g = 211;
      b = 153;
    }
  }
  // Center bright dot
  if (radial < 0.045) {
    r = 167;
    g = 139;
    b = 250;
  }

  return [r, g, b, edgeAlpha];
}

function makePng(size) {
  const signature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const stride = 1 + size * 4;
  const raw = Buffer.alloc(stride * size);
  for (let y = 0; y < size; y++) {
    const rowOff = y * stride;
    raw[rowOff] = 0;
    for (let x = 0; x < size; x++) {
      const [r, g, b, a] = renderPixel(x, y, size);
      const px = rowOff + 1 + x * 4;
      raw[px] = r;
      raw[px + 1] = g;
      raw[px + 2] = b;
      raw[px + 3] = a;
    }
  }

  const idat = zlib.deflateSync(raw, { level: 9 });
  return Buffer.concat([
    signature,
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", idat),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

function makeIco(pngBuffersWithSizes) {
  const count = pngBuffersWithSizes.length;
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(count, 4);

  const entries = [];
  let offset = 6 + count * 16;
  for (const { size, buf } of pngBuffersWithSizes) {
    const entry = Buffer.alloc(16);
    entry[0] = size >= 256 ? 0 : size;
    entry[1] = size >= 256 ? 0 : size;
    entry[2] = 0;
    entry[3] = 0;
    entry.writeUInt16LE(1, 4);
    entry.writeUInt16LE(32, 6);
    entry.writeUInt32LE(buf.length, 8);
    entry.writeUInt32LE(offset, 12);
    offset += buf.length;
    entries.push(entry);
  }
  return Buffer.concat([header, ...entries, ...pngBuffersWithSizes.map((x) => x.buf)]);
}

const p32 = makePng(32);
const p128 = makePng(128);
const p256 = makePng(256);

fs.writeFileSync(path.join(outDir, "32x32.png"), p32);
fs.writeFileSync(path.join(outDir, "128x128.png"), p128);
fs.writeFileSync(path.join(outDir, "icon.png"), p256);
fs.writeFileSync(
  path.join(outDir, "icon.ico"),
  makeIco([
    { size: 32, buf: p32 },
    { size: 128, buf: p128 },
    { size: 256, buf: p256 },
  ]),
);

console.log("Generated Tauri icons in", outDir);
