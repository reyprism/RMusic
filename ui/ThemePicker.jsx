import { useLayoutEffect, useRef, useState } from 'react'
import { observer } from 'mobx-react-lite'
import { Check, RotateCcw } from 'lucide-react'
import { tr } from './i18n.mjs'
import { brightness, colorName, defaultColor, fromHsv, normalizeHex, presets, toHsv } from './theme.mjs'

const clamp = (v) => Math.min(1, Math.max(0, v))

export default observer(function ThemePicker({ color: initial, onPreview, onApply, onCancel }) {
  const [hsv, setHsv] = useState(() => toHsv(initial))
  const [input, setInput] = useState(initial)
  const valid = normalizeHex(input)
  const color = fromHsv(hsv)
  const picker = useRef(null)
  function choose(text) {
    setInput(text)
    const value = normalizeHex(text)
    if (!value) return
    setHsv(toHsv(value, hsv.h))
    onPreview(value)
  }
  function preview(next) {
    const value = fromHsv(next)
    setHsv(next)
    setInput(value)
    onPreview(value)
  }
  function sample(event) {
    const field = event.currentTarget
    if (event.type === 'pointerdown') {
      if (event.button !== 0 || !event.isPrimary) return
      field.setPointerCapture(event.pointerId)
    } else if (!field.hasPointerCapture(event.pointerId)) return
    const box = field.getBoundingClientRect()
    preview({
      ...hsv,
      s: clamp((event.clientX - box.left) / box.width),
      v: clamp(1 - (event.clientY - box.top) / box.height),
    })
  }
  function nudge(event) {
    const step = event.shiftKey ? 0.1 : 0.01
    const next = { ...hsv }
    if (event.key === 'ArrowRight') next.s = clamp(hsv.s + step)
    else if (event.key === 'ArrowLeft') next.s = clamp(hsv.s - step)
    else if (event.key === 'ArrowUp') next.v = clamp(hsv.v + step)
    else if (event.key === 'ArrowDown') next.v = clamp(hsv.v - step)
    else return
    event.preventDefault()
    preview(next)
  }
  useLayoutEffect(() => {
    const el = picker.current
    const target = el.querySelector('[aria-pressed="true"]') || el.querySelector('.color-field')
    target.focus({ preventScroll: true })
  }, [])
  return (
    <form
      ref={picker}
      className="theme-picker"
      onSubmit={(event) => {
        event.preventDefault()
        if (valid) onApply(valid)
      }}
    >
      <h2 id="dialog-title">{tr('选择主题色')}</h2>
      <div className="color-heading">
        <b>{tr('推荐主题色')}</b>
        <span>{tr(colorName(color))}</span>
      </div>
      <div className="color-presets" role="group" aria-label={tr('推荐主题色')}>
        {presets.map(([name, hex]) => (
          <button
            key={hex}
            type="button"
            title={tr(name)}
            aria-label={tr(name)}
            aria-pressed={color === hex}
            style={{ '--sample': hex, color: brightness(hex) > 155 ? '#171727' : '#fff' }}
            onClick={() => choose(hex)}
          >
            {color === hex && <Check size={17} />}
          </button>
        ))}
      </div>
      <div className="color-heading">
        <b>{tr('自定义颜色')}</b>
        <div className={valid ? 'hex-field' : 'hex-field invalid'}>
          <span style={{ backgroundColor: color }} />
          <input
            value={input}
            aria-label={tr('主题色 HEX')}
            aria-invalid={!valid}
            spellCheck={false}
            autoComplete="off"
            placeholder="#8A68ED"
            onFocus={(event) => event.target.select()}
            onChange={(event) => choose(event.target.value)}
            onBlur={() => {
              if (valid) setInput(valid)
            }}
          />
        </div>
      </div>
      <div
        className="color-field"
        role="slider"
        tabIndex={0}
        aria-label={tr('饱和度和明度')}
        aria-description={tr('左右键调整饱和度，上下键调整明度，按住 Shift 加快调整')}
        aria-valuenow={Math.round(hsv.s * 100)}
        aria-valuetext={tr('饱和度 {s}%，明度 {v}%', {
          s: Math.round(hsv.s * 100),
          v: Math.round(hsv.v * 100),
        })}
        style={{ backgroundColor: 'hsl(' + hsv.h + ' 100% 50%)' }}
        onPointerDown={sample}
        onPointerMove={sample}
        onKeyDown={nudge}
      >
        <span style={{ left: hsv.s * 100 + '%', top: (1 - hsv.v) * 100 + '%', backgroundColor: color }} />
      </div>
      <input
        className="hue-slider"
        aria-label={tr('色相')}
        type="range"
        min="0"
        max="360"
        step="1"
        value={hsv.h}
        style={{ '--hue': 'hsl(' + hsv.h + ' 100% 50%)' }}
        onChange={(event) => preview({ ...hsv, h: event.target.valueAsNumber })}
      />
      {!valid && (
        <span className="hex-error" role="alert">
          {tr('请输入六位颜色值，例如 #8A68ED')}
        </span>
      )}
      <div className="actions">
        <button type="button" className="textbtn" onClick={() => choose(defaultColor)}>
          <RotateCcw size={15} />
          {tr('恢复默认')}
        </button>
        <button type="button" className="soft" onClick={onCancel}>
          {tr('取消')}
        </button>
        <button className="primary" type="submit" disabled={!valid}>
          {tr('应用')}
        </button>
      </div>
    </form>
  )
})
