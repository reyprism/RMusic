import { useCallback, memo, useLayoutEffect, useRef, useState } from 'react'
import { observer } from 'mobx-react-lite'
import { ChevronDown, AudioLines } from 'lucide-react'
import { tr, songTitle } from './i18n.mjs'
import { clock } from './music.mjs'
import { TrackByline, usePlayer, usePresence } from './shared.jsx'

function alignCover(section) {
  // offset* gives the untransformed layout even when an exit is interrupted.
  const art = section.querySelector('img')
  const thumb = document.querySelector('.now img')?.getBoundingClientRect()
  if (!art?.offsetWidth || !thumb) return
  const origin = section.getBoundingClientRect()
  section.style.setProperty('--cover-x', thumb.left - origin.left - art.offsetLeft + 'px')
  section.style.setProperty('--cover-y', thumb.top - origin.top - art.offsetTop + 'px')
  section.style.setProperty('--cover-scale', thumb.width / art.offsetWidth)
}

const LyricLine = observer(function LyricLine({ ms, text, live, onSeek }) {
  return (
    <button
      className={live ? 'lyric live' : 'lyric'}
      aria-current={live ? 'true' : undefined}
      onClick={() => onSeek(ms)}
      title={tr('跳转到 ') + clock(ms)}
    >
      {text.split('\n').map((line, index) => (
        <span key={index}>{line}</span>
      ))}
      <time>{clock(ms)}</time>
    </button>
  )
})

const LyricList = memo(function LyricList({ lyrics, index, onSeek }) {
  return lyrics.map(([ms, text], i) => (
    <LyricLine key={ms} ms={ms} text={text} live={i === index} onSeek={onSeek} />
  ))
})

const Lyrics = observer(function Lyrics() {
  const player = usePlayer()
  const { lyricIndex } = player.position
  const { lyrics } = player.state
  const lines = useRef(null)
  const [reading, setReading] = useState(false)
  const timer = useRef()
  const open = player.drawer
  function center(smooth) {
    const el = lines.current
    if (!open || !el) return
    const live = el.querySelector('.live')
    if (!live) {
      el.scrollTop = 0
      return
    }
    const top = live.offsetTop - (el.clientHeight - live.offsetHeight) / 2
    el.scrollTo({
      top,
      behavior: smooth && !matchMedia('(prefers-reduced-motion: reduce)').matches ? 'smooth' : 'instant',
    })
  }
  function follow() {
    clearTimeout(timer.current)
    setReading(false)
  }
  function read() {
    if (!reading) lines.current.scrollTop = lines.current.scrollTop
    setReading(true)
    clearTimeout(timer.current)
    timer.current = setTimeout(follow, 4000)
  }
  const jump = useCallback(
    (ms) => {
      follow()
      player.send('seek', { id: player.active.id, ms })
    },
    [player],
  )
  useLayoutEffect(() => {
    if (!reading) center(true)
  }, [reading, lyricIndex])
  useLayoutEffect(() => {
    follow()
    center(false)
    return () => clearTimeout(timer.current)
  }, [open, lyrics])
  return (
    <>
      <div
        ref={lines}
        className={player.settings.lyricProgress ? 'lines progressive' : 'lines'}
        style={{ '--fill': player.position.lyricProgress / 10 + '%' }}
        onWheel={read}
        onTouchMove={read}
        onKeyDown={(event) => {
          if (['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown'].includes(event.key)) read()
        }}
      >
        {!lyrics.length && <p>{tr('暂无同步歌词')}</p>}
        <LyricList lyrics={lyrics} index={lyricIndex} onSeek={jump} />
      </div>
      {reading && lyrics.length > 0 && (
        <button className="follow" onClick={follow}>
          <AudioLines size={15} />
          {tr('回到当前歌词')}
        </button>
      )}
    </>
  )
})

export default observer(function LyricsDrawer() {
  const player = usePlayer()
  const [mounted, ref] = usePresence(player.drawer, 'expand', alignCover)
  if (!mounted) return null
  const { active } = player
  const { picture } = player.state
  return (
    <section
      ref={ref}
      className={picture ? 'details ambient' : 'details'}
      inert={!player.drawer || player.queueOpen || !!player.dialog}
    >
      <button className="fold" onClick={player.details} title={tr('返回曲库')}>
        <ChevronDown size={26} />
      </button>
      <div>
        <img src={picture || '/cover-fallback.svg'} onError={player.coverFallback} alt="" />
        <h1 title={songTitle(active.title)}>{songTitle(active.title)}</h1>
        <TrackByline track={active} />
      </div>
      <Lyrics key={active.id} />
    </section>
  )
})
