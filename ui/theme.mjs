export const presets = [
  ['鸢尾紫', '#8A68ED'],
  ['湖水蓝', '#3484F6'],
  ['青碧', '#08B6AB'],
  ['松叶绿', '#41B96C'],
  ['琥珀黄', '#F2B033'],
  ['日落橙', '#FA7943'],
  ['珊瑚红', '#F45364'],
  ['蔷薇粉', '#E958A5'],
]
export const defaultColor = presets[0][1]
export const colorName = (hex) => presets.find(([, color]) => color === hex)?.[0] ?? '自定义'

export function normalizeHex(text) {
  const match = typeof text === 'string' && text.trim().match(/^#?([a-f\d]{6})$/i)
  return match ? '#' + match[1].toUpperCase() : null
}

function rgb(hex) {
  return hex
    .slice(1)
    .match(/../g)
    .map((part) => parseInt(part, 16))
}
function hexCode(channels) {
  return (
    '#' +
    channels
      .map((v) => Math.round(v).toString(16).padStart(2, '0'))
      .join('')
      .toUpperCase()
  )
}

// Hue is in degrees. Saturation and value are fractions of the picker area.
export function toHsv(hex, previousHue = 0) {
  const [r, g, b] = rgb(hex)
  const max = Math.max(r, g, b)
  const delta = max - Math.min(r, g, b)
  if (!delta) return { h: previousHue, s: 0, v: max / 255 }
  const sector = max === r ? (g - b) / delta : max === g ? (b - r) / delta + 2 : (r - g) / delta + 4
  return { h: (sector * 60 + 360) % 360, s: delta / max, v: max / 255 }
}
export function fromHsv({ h, s, v }) {
  const sector = (h % 360) / 60
  const c = v * s
  const x = c * (1 - Math.abs((sector % 2) - 1))
  const colors = [
    [c, x, 0],
    [x, c, 0],
    [0, c, x],
    [0, x, c],
    [x, 0, c],
    [c, 0, x],
  ]
  return hexCode(colors[Math.floor(sector)].map((channel) => (channel + v - c) * 255))
}

export function brightness(hex) {
  const [r, g, b] = rgb(hex)
  return 0.299 * r + 0.587 * g + 0.114 * b
}

// Keep the exact chosen color for the swatches and glass. Match the native
// Mini's foreground tones for text and icons on light and dark backgrounds.
export function themeStyle(hex) {
  const channels = rgb(hex)
  const y = brightness(hex)
  return {
    '--theme-color': hex,
    '--tone-light': hexCode(channels.map((c) => (c * 86) / Math.max(86, y))),
    '--tone-dark': hexCode(channels.map((c) => 255 - ((255 - c) * 75) / Math.max(75, 255 - y))),
  }
}
