import { observer } from 'mobx-react-lite'
import {
  HardDrive,
  Cloud,
  Search,
  Play,
  ListMusic,
  FolderPlus,
  Music2,
  Disc3,
  Plus,
  RefreshCw,
  LoaderCircle,
  Mic2,
  ListPlus,
  NotebookPen,
  ListChecks,
  Check,
  Minus,
  Trash2,
} from 'lucide-react'
import { tr, quantity } from './i18n.mjs'
import { sourceNames, listTitles, groupKey } from './player.mjs'
import { Icon, usePlayer, CreditLinks, Cover } from './shared.jsx'
export const Library = observer(function Library() {
  const player = usePlayer()
  return (
    <>
      {player.profile ? (
        <section className={['profile', player.profile.type].filter(Boolean).join(' ')}>
          <Cover id={player.profile.coverKey} />
          <div className="profile-info">
            <div className="profile-type">
              <Icon as={player.artistPage ? Mic2 : Disc3} size={15} /> {tr(listTitles[player.profile.type])} ·{' '}
              {!player.profile.scope
                ? tr('本地音乐')
                : player.state.connected
                  ? player.serverLabel
                  : tr('播放缓存')}
            </div>
            <div className="heading">
              <h1 title={player.profile.name}>{player.profile.name}</h1>
            </div>
            <div className="profile-facts">
              {!player.artistPage ? <CreditLinks track={player.profile} type="artist" /> : null}
              <span>{quantity(player.profile.count)}</span>
              {player.artistPage ? (
                <span>{quantity(player.profile.albumCount, 'albums')}</span>
              ) : player.profile.releaseDate ? (
                <span>{player.profile.releaseDate.slice(0, 10)}</span>
              ) : player.profile.year ? (
                <span>{tr('{year} 年', { year: player.profile.year })}</span>
              ) : null}
            </div>
            <div className="actions">
              <button
                className="primary"
                onClick={player.playAll}
                disabled={!player.rows.length || player.busy}
              >
                {player.playWhenLoaded ? (
                  <LoaderCircle className="spin" size={15} />
                ) : (
                  <Play size={15} fill="currentColor" />
                )}{' '}
                {player.playWhenLoaded ? tr('正在读取歌曲') : tr('播放全部')}
              </button>
              {player.relatedNas && player.state.connected ? (
                <button
                  className="soft"
                  title={tr('刷新')}
                  onClick={() => player.refresh(true)}
                  disabled={player.busy || !!player.records.pending}
                >
                  <RefreshCw className={player.busy || player.records.pending ? 'spin' : ''} size={16} />
                </button>
              ) : null}
            </div>
          </div>
        </section>
      ) : (
        <div className="heading">
          <h1 title={player.title}>{player.title}</h1>
          {player.catalog ? (
            <button className="source-label" title={tr('设置歌曲来源')} onClick={() => player.go('settings')}>
              <Icon
                as={player.source === 'nas' ? Cloud : player.source === 'local' ? HardDrive : Music2}
                size={15}
              />{' '}
              {tr('{source}来源', { source: tr(sourceNames[player.source]) })}
            </button>
          ) : null}
          {player.view === 'recent' ? (
            <button className="soft queue-entry" onClick={() => player.setQueueOpen(true)}>
              <ListMusic size={17} />
              {tr('播放队列')} <span>{player.state.queue.length}</span>
            </button>
          ) : null}
          {player.view === 'songs' && player.showLocal ? (
            <button className="soft" onClick={() => player.send('addFiles')}>
              <Plus size={16} />
              {tr('添加歌曲')}
            </button>
          ) : null}
          {player.view === 'songs' && player.showLocal ? (
            <button className="soft" onClick={() => player.send('addFolder')}>
              <FolderPlus size={16} />
              {tr('添加文件夹')}
            </button>
          ) : null}
          {player.view === 'nas' && player.state.connected ? (
            <button className="soft" onClick={() => player.manage('new')}>
              <Plus />
              {tr('新建歌单')}
            </button>
          ) : null}
          {player.activeList && player.kind === 'playlist' && player.state.connected ? (
            <button className="soft" onClick={() => player.manage('rename')}>
              <NotebookPen />
              {tr('改名')}
            </button>
          ) : null}
          {player.activeList && player.kind === 'playlist' && player.state.connected ? (
            <button className="soft" onClick={() => player.setDialog('delete')}>
              <Trash2 />
              {tr('删除歌单')}
            </button>
          ) : null}
          {player.catalog || ['nas', 'likes', 'recent'].includes(player.view) ? (
            <button
              title={tr('刷新')}
              disabled={player.state.scanning || player.busy}
              onClick={() => player.refresh(true)}
            >
              <RefreshCw className={player.busy || player.state.scanning ? 'spin' : ''} />
            </button>
          ) : null}
        </div>
      )}
      {player.searchGroups.length ? (
        <div className="search-groups">
          {player.searchGroups.map((item) => (
            <button
              key={item.type + groupKey(item)}
              onClick={() =>
                item.type === 'playlist' ? player.go('nas', item, 'playlist') : player.openGroup(item)
              }
            >
              <Icon
                as={item.type === 'artist' ? Mic2 : item.type === 'album' ? Disc3 : ListMusic}
                size={15}
              />
              <span>
                {tr(listTitles[item.type]) || tr('歌单')} · {item.name}
              </span>
            </button>
          ))}
        </div>
      ) : null}
      <ListTools />
      <Collections />
    </>
  )
})
const ListTools = observer(function ListTools() {
  const player = usePlayer()
  return (
    <>
      {player.view !== 'nas' || player.state.connected ? (
        <div
          className={[
            'options',
            player.detail ? 'profile-tools' : '',
            player.selecting ? 'selection-tools' : '',
          ]
            .filter(Boolean)
            .join(' ')}
        >
          {player.selecting ? (
            <>
              <button
                className="select-all"
                role="checkbox"
                aria-checked={player.selectAllState}
                aria-label={player.selectAllLabel}
                title={player.selectAllLabel}
                disabled={!player.selectableRows.length && !player.selectionHasMore}
                onClick={player.toggleSelectAll}
              >
                {player.selectingAll ? (
                  <LoaderCircle className="spin" size={17} />
                ) : (
                  <span>
                    {player.selectAllState === 'true' ? (
                      <Check size={13} />
                    ) : player.selectAllState === 'mixed' ? (
                      <Minus size={13} />
                    ) : null}
                  </span>
                )}
              </button>
              <span aria-live="polite">
                {player.selectingAll
                  ? tr('正在读取歌曲')
                  : tr('已选 {count} 首', { count: player.selection.size })}
              </span>
            </>
          ) : player.artistPage ? (
            <div className="tabs" role="group" aria-label={tr('歌手作品')}>
              <button aria-pressed={!player.albumTab} onClick={() => player.setAlbumTab(false)}>
                {tr('歌曲')} <small>{player.profile.count}</small>
              </button>
              <button aria-pressed={player.albumTab} onClick={() => player.setAlbumTab(true)}>
                {tr('专辑')} <small>{player.profile.albumCount}</small>
              </button>
            </div>
          ) : player.detail ? (
            <h2>{tr('歌曲列表')}</h2>
          ) : (
            <>
              {!player.groupPage ? (
                <button className="primary" onClick={player.playAll} disabled={!player.rows.length}>
                  <Play size={15} fill="currentColor" />
                  {tr('播放全部')}
                </button>
              ) : null}
              <span>{quantity(player.listCount, player.view)}</span>
            </>
          )}
          {player.inCloud &&
          !player.state.connected &&
          !player.state.restoring &&
          (player.catalog || player.view === 'search') ? (
            <button className="textbtn" onClick={player.userMenu}>
              <Cloud size={16} />
              {tr('连接服务器')}
            </button>
          ) : null}
          {player.canSelect ? (
            <button
              className="textbtn toggle-selection"
              onClick={() => (player.selecting ? player.resetSelection() : player.setSelecting(true))}
            >
              <ListChecks size={16} />
              {player.selecting ? tr('取消多选') : tr('多选')}
            </button>
          ) : null}
          {player.selecting && player.canSelect ? (
            <>
              <button
                className="textbtn"
                disabled={!player.selection.size || player.selectingAll}
                onClick={() => player.manage('add')}
              >
                <ListPlus size={16} />
                {tr('加入歌单')}
              </button>
              {!player.navidrome ? (
                <button
                  className="textbtn delete-selected"
                  disabled={!!player.batchDeleteReason}
                  title={player.batchDeleteReason || tr('删除飞牛原文件和本机播放缓存')}
                  onClick={() => player.manage('deleteTracks')}
                >
                  <Trash2 size={16} />
                  {player.deleteLabel()}
                </button>
              ) : null}
            </>
          ) : null}
          {player.view !== 'search' ? (
            <div className="search filter">
              <Search size={15} />
              <input
                value={player.filter}
                onInput={(event) => player.setFilter(event.target.value)}
                placeholder={
                  player.groupPage
                    ? player.view === 'artists'
                      ? tr('筛选歌手')
                      : tr('筛选专辑或歌手')
                    : tr('筛选当前列表')
                }
                aria-label={tr('筛选')}
              />
            </div>
          ) : null}
        </div>
      ) : null}
    </>
  )
})
const Collections = observer(function Collections() {
  const player = usePlayer()
  return (
    <>
      {player.groupPage && player.shown.length ? (
        <div className={['groups', player.view === 'artists' ? 'portraits' : ''].filter(Boolean).join(' ')}>
          {player.shown.map((item, i) => (
            <article className="collection" key={groupKey(item)}>
              <button className="collection-link" onClick={() => player.openGroup(item)} title={item.name}>
                <Cover group={item} hue={i * 37} />
                <b>{item.name}</b>
              </button>
              {item.type === 'album' ? <CreditLinks track={item} type="artist" /> : null}
              <div className="collection-counts">
                {player.source === 'all' && !player.albumTab ? (
                  <span className="origin" title={item.scope ? player.serverLabel : tr('本地')}>
                    <Icon as={item.scope ? Cloud : HardDrive} size={14} />
                  </span>
                ) : null}
                <span>{quantity(item.count ?? '—')}</span>
                {item.type === 'artist' ? <span>· {quantity(item.albumCount ?? '—', 'albums')}</span> : null}
              </div>
            </article>
          ))}
        </div>
      ) : null}
    </>
  )
})
