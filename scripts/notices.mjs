// Generate from the locked Windows dependency graph and the installed UI tree.
import { execFileSync } from 'node:child_process'
import { dirname, join } from 'node:path'
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'

const read = (path) => readFileSync(path, 'utf8').replace(/\r\n/g, '\n').trim()
const licenses = new Map()
function include(name, files) {
  if (!files.length) throw new Error('Missing license for ' + name)
  for (const path of files) {
    const text = read(path)
    if (!text || text.includes('\0')) throw new Error('Invalid notice for ' + name)
    if (!licenses.has(text)) licenses.set(text, [])
    licenses.get(text).push(name)
  }
}

const metadata = execFileSync('cargo', [
  'metadata', '--locked', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-msvc',
], { encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 })
for (const pkg of JSON.parse(metadata).packages) {
  if (!pkg.source) continue
  const dir = dirname(pkg.manifest_path)
  const files = readdirSync(dir, { withFileTypes: true })
    .filter((f) => f.isFile() && /^(license|licence|copying|copyright|notice)([.-]|$)/i.test(f.name))
    .map((f) => join(dir, f.name))
  // The WebView2 bindings publish their MIT license at the workspace root.
  if (pkg.name.startsWith('webview2-com') && !files.length) files.push('docs/webview2-rs-LICENSE.txt')
  include(pkg.name + ' ' + pkg.version + ' (' + pkg.license + ')', files)
}
for (const [dir, pkg] of Object.entries(JSON.parse(read('package-lock.json')).packages)) {
  if (!dir || pkg.dev) continue
  include(dir.split('node_modules/').at(-1) + ' ' + pkg.version + ' (' + pkg.license + ')', [join(dir, 'LICENSE')])
}
const parts = ['RMusic • Third-party notices / 第三方声明',
  'This inventory also includes build and test dependencies. Each license applies to its own components.',
  'WebView2 bindings license from https://github.com/wravery/webview2-rs/blob/b74dc5e2b394044bea5191052868ce7a106c202c/LICENSE']
for (const [text, names] of licenses) parts.push('='.repeat(72), names.sort().join('\n'), text)
writeFileSync(process.argv[2], parts.join('\n\n') + '\n')
