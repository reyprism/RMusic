import { useEffect, useRef, useState } from 'react'
import { observer } from 'mobx-react-lite'
import { tr } from './i18n.mjs'
import { clock } from './music.mjs'
import { CommitRange, usePlayer } from './shared.jsx'

export default observer(function SeekBar() {
  const player = usePlayer()
  const { ms, duration } = player.position
  const [draft, setDraft] = useState(null)
  const timer = useRef(null)
  const preview = Math.min(duration, draft ?? ms)
  function reset() {
    clearTimeout(timer.current)
    timer.current = null
    setDraft(null)
  }
  function input(event) {
    clearTimeout(timer.current)
    timer.current = null
    setDraft(event.target.valueAsNumber)
  }
  function commit(event) {
    input(event)
    player.send('seek', { id: player.active?.id, ms: event.target.valueAsNumber })
    // Hold the selected time while MediaPlayer finishes the asynchronous seek.
    timer.current = setTimeout(reset, 1200)
  }
  useEffect(() => {
    if (timer.current != null && Math.abs(ms - draft) < 750) reset()
  }, [ms, draft])
  useEffect(() => () => clearTimeout(timer.current), [])
  return (
    <div className="seek">
      <span>{clock(preview)}</span>
      <CommitRange
        min="0"
        max={duration || 1}
        value={preview}
        disabled={!duration}
        style={{ '--v': (preview / (duration || 1)) * 100 + '%' }}
        onInput={input}
        onCommit={commit}
        onPointerCancel={reset}
        onBlur={() => {
          if (timer.current == null) reset()
        }}
        aria-valuetext={clock(preview)}
        aria-label={tr('播放进度')}
      />
      <span>{clock(duration)}</span>
    </div>
  )
})
