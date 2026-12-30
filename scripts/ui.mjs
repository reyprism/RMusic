import { mkdir, writeFile } from 'node:fs/promises'
import sharp from 'sharp'
import { build } from 'esbuild'

await mkdir('dist', { recursive: true })
// Keep the same SVG artwork available to the native player without a WebView.
for (const name of ['cover-fallback', 'expand']) {
  const pixels = await sharp(`assets/${name}.svg`, { density: 384 })
    .resize(96, 96)
    .ensureAlpha()
    .raw()
    .toBuffer()
  for (let i = 0; i < pixels.length; i += 4) {
    const red = pixels[i]
    pixels[i] = pixels[i + 2]
    pixels[i + 2] = red
  }
  await writeFile(`dist/${name}.bgra`, pixels)
}
await build({
  entryPoints: ['ui/main.jsx'],
  jsx: 'automatic',
  bundle: true,
  platform: 'browser',
  target: 'chrome115',
  outfile: 'dist/app.js',
  minify: true,
  legalComments: 'eof',
  define: {
    'process.env.NODE_ENV': '"production"',
  },
})
