import { createContext, Fragment, useContext, useLayoutEffect, useRef, useState } from 'react'
import { observer } from 'mobx-react-lite'
import { Music2, Disc3, Mic2 } from 'lucide-react'
import { credits } from './music.mjs'
import { tr } from './i18n.mjs'
import { listTitles } from './player.mjs'

export const PlayerContext = createContext(null)
export const usePlayer = () => useContext(PlayerContext)
export const libNav = [
  ['songs', '歌曲', Music2],
  ['albums', '专辑', Disc3],
  ['artists', '歌手', Mic2],
]

export function Icon({ as: Component, ...props }) {
  return <Component {...props} />
}

export const CreditLinks = observer(function CreditLinks({ track, type, inert }) {
  const player = usePlayer()
  const parts = credits(track, type)
  return (
    <span className={'credits ' + type + (parts.length > 3 ? ' many' : '')} inert={inert}>
      {parts.length
        ? parts.map((credit, index) => (
            <Fragment key={credit.guid || credit.name + index}>
              {index > 0 && ' / '}
              <button
                type="button"
                title={tr('查看{kind}「{name}」的歌曲', { kind: tr(listTitles[type]), name: credit.name })}
                onClick={() => player.showRelated(track, type, credit)}
              >
                {credit.name}
              </button>
            </Fragment>
          ))
        : type === 'artist'
          ? tr('未知歌手')
          : tr('单曲')}
    </span>
  )
})

export function TrackByline({ track }) {
  return (
    <p className="byline">
      <CreditLinks track={track} type="artist" />
      <span aria-hidden="true">/</span>
      <CreditLinks track={track} type="album" />
    </p>
  )
}

export const Cover = observer(function Cover({ group, id = group?.coverKey, hue }) {
  const player = usePlayer()
  const image = useRef(null)
  const url = player.covers.get(id)
  useLayoutEffect(() => player.observeCover(image.current, group), [player, group, id])
  return (
    <img
      ref={image}
      data-track={id || ''}
      alt=""
      src={url || '/cover-fallback.svg'}
      onError={player.coverFallback}
      className={hue != null && !url ? 'fallback' : undefined}
      style={hue == null ? undefined : { '--h': hue + 'deg' }}
    />
  )
})

// React onChange fires continuously for a range. Use the native change event
// to commit a seek or opacity setting only when the gesture finishes.
export function CommitRange({ onCommit, ...props }) {
  const ref = useRef(null)
  useLayoutEffect(() => {
    const el = ref.current
    el.addEventListener('change', onCommit)
    return () => el.removeEventListener('change', onCommit)
  }, [onCommit])
  return <input ref={ref} type="range" {...props} />
}

// Retain an exiting overlay only while its CSS transition is still running.
// A reopened overlay cancels the old completion instead of unmounting mid-enter.
export function usePresence(value, name, measure) {
  const ref = useRef(null)
  const [previous, setPrevious] = useState(value)
  const open = !!value
  useLayoutEffect(() => {
    if (value) setPrevious(value)
  }, [value])
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) {
      if (!open) setPrevious(null)
      return
    }
    const phase = name + (open ? '-enter' : '-leave')
    const active = phase + '-active',
      from = phase + '-from',
      to = phase + '-to'
    measure?.(el)
    el.classList.add(active, from)
    el.getBoundingClientRect()
    el.classList.replace(from, to)
    let cancelled = false
    const clear = () => el.classList.remove(active, from, to)
    Promise.allSettled(el.getAnimations().map((a) => a.finished)).then(() => {
      if (cancelled) return
      clear()
      if (!open) setPrevious(null)
    })
    return () => {
      cancelled = true
      clear()
    }
  }, [open, name, measure])
  return [value || previous, ref]
}
