import sharp from 'sharp'
import { writeFile } from 'node:fs/promises'
// PNG-compressed ICO layers supported by the target Windows 11 shell.
const sizes = [16, 20, 24, 28, 32, 40, 48, 64, 96, 128, 256]
const header = Buffer.alloc(6 + 16 * sizes.length)
header.writeUInt16LE(1, 2)
header.writeUInt16LE(sizes.length, 4)
let offset = header.length
const layers = []
for (const [i, size] of sizes.entries()) {
  const png = await sharp('assets/rmusic-original.png').resize(size, size).ensureAlpha().png().toBuffer()
  const at = 6 + i * 16
  header[at] = header[at + 1] = size % 256
  header.writeUInt16LE(1, at + 4)
  header.writeUInt16LE(32, at + 6)
  header.writeUInt32LE(png.length, at + 8)
  header.writeUInt32LE(offset, at + 12)
  offset += png.length
  layers.push(png)
  if (size === 128) await writeFile('assets/rmusic.png', png)
}
await writeFile('assets/rmusic.ico', Buffer.concat([header, ...layers]))
