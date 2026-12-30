import { useRef, useLayoutEffect } from 'react'
import { observer } from 'mobx-react-lite'
import {
  AudioLines,
  Heart,
  Database,
  Play,
  Music2,
  Disc3,
  RefreshCw,
  LoaderCircle,
  Mic2,
  Ellipsis,
  ArrowUp,
  ArrowDown,
  Check,
} from 'lucide-react'
import { tr, songTitle } from './i18n.mjs'
import { sortable } from './player.mjs'
import { clock } from './music.mjs'
import { Icon, usePlayer, CreditLinks, Cover } from './shared.jsx'
export const Tracks = observer(function Tracks() {
  const player = usePlayer()
  return (
    <>
      {!player.groupPage && player.rows.length ? (
        <div className={['tracks', player.view === 'home' ? 'simple' : ''].filter(Boolean).join(' ')}>
          {player.view !== 'home' ? (
            <div className="track captions">
              <span>#</span>
              <div>
                <SortButton field="title" /> / <SortButton field="artist" />
              </div>
              <SortButton field="album" />
              <span>{tr('来源')}</span>
              <span />
              <SortButton field="duration" />
              <span />
            </div>
          ) : null}
          {player.shown.map((t, i) => (
            <TrackRow key={t.id} t={t} i={i} />
          ))}
        </div>
      ) : null}
      {player.canLoadMore ? <LoadEdge key={player.loaded} /> : null}
      <ListStatus />
    </>
  )
})
const TrackRow = observer(function TrackRow({ t, i }) {
  const player = usePlayer()
  const playing = player.isCurrent(t) && player.position.playing
  const picking = player.picking(t)
  const chosen = player.selection.has(t.id)
  return (
    <div
      className={[
        'track',
        player.isCurrent(t) ? 'current' : '',
        chosen ? 'chosen' : '',
        picking ? 'picking' : '',
      ]
        .filter(Boolean)
        .join(' ')}
      onClickCapture={(event) => player.selectTrack(t, event)}
      onContextMenu={(event) => {
        event.preventDefault()
        player.context(event, t)
      }}
      onDoubleClick={(event) =>
        !player.selecting && !event.target.closest('button, .credits') && player.play(t)
      }
    >
      {picking ? (
        <button
          className="select-track"
          role="checkbox"
          aria-checked={chosen}
          aria-label={tr('选择 ') + songTitle(t.title)}
        >
          <span>{chosen ? <Check size={13} /> : null}</span>
        </button>
      ) : (
        <button
          className="sequence"
          onClick={(event) => player.play(t, event)}
          title={playing ? tr('暂停') : tr('播放')}
        >
          {playing ? (
            <AudioLines />
          ) : (
            <span>{String(player.localAlbum && t.trackNumber ? t.trackNumber : i + 1).padStart(2, '0')}</span>
          )}
          <Play className="hoverplay" fill="currentColor" size={15} />
        </button>
      )}
      <div className="who" inert={picking}>
        <button
          className="art"
          aria-label={(playing ? tr('暂停 ') : tr('播放 ')) + songTitle(t.title)}
          onClick={(event) => player.play(t, event)}
        >
          <Cover id={t.id} hue={i * 47} />
        </button>
        <div>
          <button
            className="song-title"
            title={songTitle(t.title)}
            onClick={(event) => player.play(t, event)}
          >
            <b>{songTitle(t.title)}</b>
          </button>
          <CreditLinks track={t} type="artist" />
        </div>
      </div>
      <CreditLinks track={t} type="album" inert={picking} />
      <span className="tag">
        {t.path ? tr('本地') : player.available.has(t.id) ? tr('缓存') : tr('远程')} <em>{t.format}</em>
      </span>
      <button
        className={player.liked(t) ? 'heart' : ''}
        title={player.liked(t) ? tr('取消喜欢') : tr('喜欢')}
        onClick={(event) => {
          event.stopPropagation()
          player.send('like', { id: t.id })
        }}
      >
        <Heart size={16} />
      </button>
      <span>{t.duration ? clock(t.duration) : '--:--'}</span>
      <button className="more" title={tr('更多操作')} onClick={(event) => player.context(event, t)}>
        <Ellipsis size={17} />
      </button>
    </div>
  )
})
const ListStatus = observer(function ListStatus() {
  const player = usePlayer()
  return (
    <>
      {player.loadFailed ? (
        <div className="loading load-error" role="status">
          <span>{player.currentList.error || tr('加载失败，请重试')}</span>
          <button className="soft" onClick={player.loadPage}>
            <RefreshCw size={15} />
            {tr('重新加载')}
          </button>
        </div>
      ) : player.loading ||
        (player.state.scanning && player.showLocal) ||
        (player.inCloud && player.state.restoring) ? (
        <div className="loading" role="status">
          <LoaderCircle className="spin" />
          {player.loading
            ? tr('正在加载曲库')
            : player.state.scanning
              ? tr('正在扫描本地文件')
              : tr('正在恢复连接')}
        </div>
      ) : !player.entries.length && !player.canLoadMore && player.view !== 'home' ? (
        <div className="empty">
          <Icon
            as={
              player.view === 'cache'
                ? Database
                : player.groupPage
                  ? player.view === 'artists'
                    ? Mic2
                    : Disc3
                  : Music2
            }
            size={42}
            strokeWidth={1.3}
          />
          <h2>
            {player.filter
              ? tr('没有匹配的结果')
              : player.view === 'cache'
                ? tr('暂无离线缓存')
                : player.groupPage
                  ? player.view === 'artists'
                    ? tr('暂无歌手')
                    : tr('暂无专辑')
                  : tr('暂无歌曲')}
          </h2>
          {player.filter ? (
            <p>{tr('试试其他筛选词。')}</p>
          ) : player.view === 'cache' ? (
            <p>{tr('完整接收的远程音频将保存在这里。')}</p>
          ) : player.view === 'search' ? (
            <p>{tr('试试其他曲名、歌手或专辑。')}</p>
          ) : player.catalog && !player.showLocal && !player.state.connected ? (
            <p>{tr('连接服务器后即可浏览曲库。')}</p>
          ) : player.catalog && player.showLocal ? (
            <p>{tr('添加本地音乐后，歌曲会按专辑和歌手自动归类。')}</p>
          ) : player.detail ? (
            <p>{tr('当前音乐库中没有对应的作品。')}</p>
          ) : (
            <p>{tr('播放音乐后再来看看吧。')}</p>
          )}
          {player.view === 'nas' && !player.state.connected ? (
            <button className="primary" onClick={player.userMenu}>
              {tr('连接服务器')}
            </button>
          ) : null}
          {player.catalog && player.showLocal && !player.filter ? (
            <button className="soft" onClick={() => player.send('addFolder')}>
              {tr('添加文件夹')}
            </button>
          ) : null}
        </div>
      ) : null}
    </>
  )
})
const SortButton = observer(function SortButton({ field }) {
  const player = usePlayer()
  return (
    <button
      className="sort"
      title={tr('按{column}排序', { column: tr(sortable[field]) })}
      onClick={() => player.toggleSort(field)}
    >
      {tr(sortable[field])}
      {player.sort === field ? <Icon as={player.direction === 1 ? ArrowUp : ArrowDown} size={12} /> : null}
    </button>
  )
})
function LoadEdge() {
  const player = usePlayer()
  const edge = useRef(null)
  useLayoutEffect(() => {
    const el = edge.current
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (el.isConnected && entry.isIntersecting) player.loadMore()
      },
      { root: el.closest('main'), rootMargin: '0px 0px 64px' },
    )
    observer.observe(el)
    return () => observer.disconnect()
  }, [player])
  return <div ref={edge} className="load-edge" aria-hidden="true" />
}
