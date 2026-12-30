import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { observer } from 'mobx-react-lite'
import { X, Trash2, GripVertical, AudioLines, Pause, Play, LocateFixed } from 'lucide-react'
import { tr, quantity, artistName, songTitle } from './i18n.mjs'
import { usePlayer, usePresence, Icon } from './shared.jsx'

const rowHeight = 56

export default observer(function QueueDrawer() {
  const player = usePlayer()
  const [mounted, ref] = usePresence(player.queueOpen, 'queue')
  if (!mounted) return null
  return (
    <div
      ref={ref}
      className="queue-mask"
      inert={!player.queueOpen || !!player.dialog}
      onClick={(event) => {
        if (event.currentTarget === event.target) player.setQueueOpen(false)
      }}
    >
      <QueueList />
    </div>
  )
})

const QueueList = observer(function QueueList() {
  const player = usePlayer()
  const { queue: items } = player.state
  const { queueOpen: open } = player
  const current = player.active?.id
  const list = useRef(null)
  const [top, setTop] = useState(0)
  const [height, setHeight] = useState(800)
  const drag = useRef(null)
  const [target, setTarget] = useState(-1)
  const active = useMemo(() => items.findIndex((t) => t.id === current), [items, current])
  const pageSize = Math.ceil(height / rowHeight) + 8
  const first = Math.max(0, Math.min(items.length - pageSize, Math.floor(top / rowHeight) - 4))
  const visible = items.slice(first, first + pageSize)
  function locate() {
    const el = list.current
    el.scrollTop = Math.max(0, (active + 0.5) * rowHeight - el.clientHeight / 2)
    setTop(el.scrollTop)
  }
  useLayoutEffect(() => {
    const resize = new ResizeObserver(([entry]) => setHeight(entry.contentRect.height))
    resize.observe(list.current)
    return () => resize.disconnect()
  }, [])
  useLayoutEffect(() => {
    if (open) locate()
  }, [open])

  function move(id, index) {
    if (index >= 0 && index < items.length) player.queueEdit({ op: 'move', id, index })
  }
  function indexAt(y) {
    const el = list.current
    const offset = y - el.getBoundingClientRect().top + el.scrollTop
    return Math.min(items.length - 1, Math.max(0, Math.floor(offset / rowHeight)))
  }
  function update() {
    const d = drag.current
    if (!d) return
    const el = list.current
    const box = el.getBoundingClientRect()
    if (d.y < box.top + 28) el.scrollTop -= 8
    if (d.y > box.bottom - 28) el.scrollTop += 8
    setTarget(indexAt(d.y))
    d.frame = requestAnimationFrame(update)
  }
  function start(event, id) {
    if (event.button !== 0 || drag.current) return
    event.preventDefault()
    // Capture on the list because a virtualized row may disappear while scrolling.
    list.current.setPointerCapture(event.pointerId)
    drag.current = { id, pointer: event.pointerId, y: event.clientY }
    update()
  }
  function stop() {
    const d = drag.current
    if (!d) return
    drag.current = null
    cancelAnimationFrame(d.frame)
    if (list.current?.hasPointerCapture(d.pointer)) list.current.releasePointerCapture(d.pointer)
  }
  function cancel() {
    stop()
    setTarget(-1)
  }
  function drop(event) {
    if (event.pointerId !== drag.current?.pointer) return
    const { id } = drag.current
    const index = indexAt(event.clientY)
    cancel()
    if (id !== items[index]?.id) move(id, index)
  }
  useLayoutEffect(() => {
    setTarget(-1)
    return stop
  }, [open, items])
  return (
    <section className="queue-drawer" aria-label={tr('播放队列')} role="dialog">
      <div className="queue-title">
        <h2>{tr('播放队列')}</h2>
        <span>
          {quantity(items.length)}
          {player.position.mode === 'shuffle' ? tr(' · 随机顺序') : ''}
        </span>
        <button title={tr('定位当前歌曲')} disabled={active < 0} onClick={locate}>
          <LocateFixed size={17} />
        </button>
        <button
          title={tr('清空队列')}
          disabled={!items.length}
          onClick={() => player.setDialog('clearQueue')}
        >
          <Trash2 size={17} />
        </button>
        <button title={tr('关闭队列')} onClick={() => player.setQueueOpen(false)}>
          <X />
        </button>
      </div>
      {!items.length && (
        <div className="empty">
          <AudioLines size={36} />
          <h2>{tr('队列为空')}</h2>
          <p>{tr('右键点击歌曲，可选择下一首播放或加入队尾。')}</p>
        </div>
      )}
      <div
        ref={list}
        className="queue-list"
        onScroll={(event) => setTop(event.currentTarget.scrollTop)}
        onPointerMove={(event) => {
          if (drag.current?.pointer === event.pointerId) drag.current.y = event.clientY
        }}
        onPointerUp={drop}
        onPointerCancel={cancel}
        onLostPointerCapture={cancel}
      >
        <div style={{ height: items.length * rowHeight, paddingTop: first * rowHeight }}>
          {visible.map((track, i) => {
            const index = first + i
            const playing = track.id === current && player.position.playing
            return (
              <div
                key={track.id}
                className={[
                  'queue-row',
                  track.id === current && 'current',
                  drag.current?.id === track.id && 'moving',
                  target === index && 'target',
                ]
                  .filter(Boolean)
                  .join(' ')}
                style={{ height: rowHeight }}
              >
                <button
                  className="grip"
                  title={tr('拖动排序，或用上下方向键移动')}
                  onPointerDown={(event) => start(event, track.id)}
                  onKeyDown={(event) => {
                    if (!['ArrowUp', 'ArrowDown'].includes(event.key)) return
                    event.preventDefault()
                    move(track.id, index + (event.key === 'ArrowUp' ? -1 : 1))
                  }}
                >
                  <GripVertical size={16} />
                </button>
                <button
                  className="queue-track"
                  onClick={(event) => event.detail < 2 && player.queuePlay(track)}
                >
                  {playing ? <AudioLines size={16} /> : <small>{index + 1}</small>}
                  <span>
                    <b>{songTitle(track.title)}</b>
                    <small>{artistName(track.artist)}</small>
                  </span>
                  <Icon as={playing ? Pause : Play} size={15} fill="currentColor" />
                </button>
                <button
                  title={tr('移出队列')}
                  onClick={() => player.queueEdit({ op: 'remove', id: track.id })}
                >
                  <X size={16} />
                </button>
              </div>
            )
          })}
        </div>
      </div>
    </section>
  )
})
