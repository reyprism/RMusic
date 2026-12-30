import { useRef, useLayoutEffect } from 'react'
import { observer } from 'mobx-react-lite'
import { Play, Pause, FolderOpen, Disc3, X, Mic2, ListPlus, ListEnd, ListStart, Trash2 } from 'lucide-react'
import { tr } from './i18n.mjs'
import { credits } from './music.mjs'
import { Icon, usePlayer } from './shared.jsx'
export const TrackMenu = observer(function TrackMenu() {
  const player = usePlayer()
  const menuEl = useRef(null)
  const menu = player.menu
  useLayoutEffect(() => {
    const el = menuEl.current
    if (!el) return
    el.style.left = Math.max(8, Math.min(menu.x, innerWidth - el.offsetWidth - 8)) + 'px'
    el.style.top = Math.max(8, Math.min(menu.y, innerHeight - el.offsetHeight - 8)) + 'px'
    el.focus({ preventScroll: true })
  }, [menu])
  if (!menu) return null
  const { track } = menu
  return (
    <div
      className="track-menu"
      ref={menuEl}
      tabIndex="-1"
      style={{ left: menu.x + 'px', top: menu.y + 'px' }}
      onClick={() => player.closeMenu()}
      onContextMenu={(event) => {
        event.preventDefault()
      }}
      onBlur={(event) => !event.currentTarget.contains(event.relatedTarget) && player.closeMenu()}
    >
      <button onClick={() => player.play(track)}>
        <Icon as={player.isCurrent(track) && player.position.playing ? Pause : Play} />
        {player.isCurrent(track) && player.position.playing ? tr('暂停') : tr('播放')}
      </button>
      {!player.isCurrent(track) ? (
        <>
          <button onClick={() => player.queueEdit({ op: 'next', id: track.id })}>
            <ListStart />
            {tr('下一首播放')}
          </button>
          <button onClick={() => player.queueEdit({ op: 'append', id: track.id })}>
            <ListEnd />
            {tr('加入队尾')}
          </button>
        </>
      ) : null}
      {player.queueIds.has(track.id) ? (
        <button onClick={() => player.queueEdit({ op: 'remove', id: track.id })}>
          <X />
          {tr('移出队列')}
        </button>
      ) : null}
      <hr />
      {credits(track, 'artist').map((person) => (
        <button key={person.guid || person.name} onClick={() => player.showRelated(track, 'artist', person)}>
          <Mic2 />
          <span>
            {tr('歌手 ·')} {person.name}
          </span>
        </button>
      ))}
      {track.album ? (
        <button onClick={() => player.showRelated(track, 'album', credits(track, 'album')[0])}>
          <Disc3 />
          <span>
            {tr('专辑 ·')} {track.album}
          </span>
        </button>
      ) : null}
      {track.path ? (
        <>
          <button onClick={() => player.send('reveal', { id: track.id })}>
            <FolderOpen />
            {tr('在资源管理器中显示')}
          </button>
          {player.settings.files?.includes(track.path) ? (
            <button onClick={() => player.send('removeFile', { id: track.path })}>
              <X />
              {tr('移除单独导入记录')}
            </button>
          ) : null}
        </>
      ) : player.state.connected ? (
        <>
          <button onClick={() => player.manage('add', track)}>
            <ListPlus />
            {tr('加入歌单')}
          </button>
          {player.kind === 'playlist' && player.view === 'nas' ? (
            <button onClick={() => player.manage('remove', track)}>
              <X />
              {tr('移出歌单')}
            </button>
          ) : null}
        </>
      ) : null}
      {!track.path && !player.navidrome ? (
        <>
          <hr />
          <button
            className="delete-song"
            disabled={!!player.deleteUnavailable(track)}
            title={player.deleteUnavailable(track) || tr('删除飞牛原文件和本机播放缓存')}
            onClick={() => player.manage('deleteTrack', track)}
          >
            <Trash2 />
            {player.deleteLabel(track)}
          </button>
        </>
      ) : null}
    </div>
  )
})
