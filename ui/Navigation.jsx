import { observer } from 'mobx-react-lite'
import {
  House,
  Heart,
  History,
  Settings2,
  ChevronLeft,
  ChevronRight,
  Search,
  PictureInPicture2,
  ListMusic,
  X,
  Plus,
  RefreshCw,
  PanelLeft,
} from 'lucide-react'
import { tr, locale } from './i18n.mjs'
import { usePlayer, libNav } from './shared.jsx'
import NavRail from './NavRail.jsx'
const homeNav = [
  ['home', '首页', House],
  ['likes', '我喜欢', Heart],
  ['recent', '最近播放', History],
]
export const Sidebar = observer(function Sidebar() {
  const player = usePlayer()
  return (
    <aside inert={player.blocked}>
      <div className="brand">
        <img src="/rmusic.png" width="33" height="33" alt="" />
        <b>RMusic</b>
      </div>
      <NavRail
        settings={
          <button
            className={['setting', !!player.state.update?.latest ? 'has-update' : '']
              .filter(Boolean)
              .join(' ')}
            aria-current={['settings', 'cache'].includes(player.view) ? 'page' : null}
            title={tr('设置')}
            onClick={() => player.go('settings')}
          >
            <Settings2 />
            <span>{tr('设置')}</span>
          </button>
        }
      >
        {homeNav.map(([k, n, I]) => (
          <button
            key={k}
            aria-current={player.view === k ? 'page' : null}
            title={tr(n)}
            onClick={() => player.go(k)}
          >
            <I />
            <span>{k === 'recent' && locale.value === 'en' ? tr('最近') : tr(n)}</span>
          </button>
        ))}
        <small>{tr('音乐库')}</small>
        {libNav.map(([k, n, I]) => (
          <button
            key={k}
            aria-current={player.activeNav === k ? 'page' : null}
            title={tr(n)}
            onClick={() => player.go(k)}
          >
            <I />
            <span>{tr(n)}</span>
          </button>
        ))}
        {player.state.connected && player.showNas ? (
          <small>
            {tr('我的歌单')}
            <button title={tr('创建歌单')} onClick={() => player.manage('new')}>
              <Plus size={16} />
            </button>
          </small>
        ) : null}
        {player.playlistsFailed && player.showNas && player.state.connected ? (
          <button title={tr('重新加载歌单')} onClick={player.requestPlaylists}>
            <RefreshCw size={16} />
            <span>{tr('重新加载歌单')}</span>
          </button>
        ) : null}
        {player.playlists.map((item) => (
          <button
            key={item.guid}
            title={item.name}
            aria-current={player.kind === 'playlist' && player.activeList?.guid === item.guid ? 'page' : null}
            onClick={() => player.go('nas', item, 'playlist')}
          >
            <ListMusic />
            <span>{item.name}</span>
          </button>
        ))}
      </NavRail>
    </aside>
  )
})
export const Header = observer(function Header() {
  const player = usePlayer()
  return (
    <header inert={player.blocked}>
      <button title={tr('展开或收起导航')} onClick={() => player.setMiniNav(!player.miniNav)}>
        <PanelLeft />
      </button>
      <button title={tr('后退')} disabled={!player.past.length} onClick={() => player.back()}>
        <ChevronLeft />
      </button>
      <button title={tr('前进')} disabled={!player.future.length} onClick={() => player.back(true)}>
        <ChevronRight />
      </button>
      <form
        className="search"
        onSubmit={(event) => {
          event.preventDefault()
          player.runSearch()
        }}
        onBlur={(event) => !event.currentTarget.contains(event.relatedTarget) && player.setSearchOpen(false)}
      >
        <Search size={16} />
        <input
          value={player.search}
          onInput={player.searchInput}
          onCompositionEnd={player.searchInput}
          onFocus={() => player.setSearchOpen(true)}
          onClick={() => player.setSearchOpen(true)}
          maxLength="120"
          placeholder={tr('搜索歌曲、歌手或专辑')}
          aria-label={tr('搜索音乐')}
        />
        {player.search ? (
          <button type="button" title={tr('清空')} onClick={player.clearSearch}>
            <X size={15} />
          </button>
        ) : (
          <kbd>Ctrl K</kbd>
        )}
        {player.searchOpen && !player.search && player.searches.length ? (
          <div className="search-history">
            <div>
              <b>{tr('最近搜索')}</b>
              <button type="button" onClick={() => player.storeSearches([])}>
                {tr('清空')}
              </button>
            </div>
            {player.searches.map((text) => (
              <button type="button" key={text} onClick={() => player.repeatSearch(text)}>
                {text}
              </button>
            ))}
          </div>
        ) : null}
      </form>
      <button
        className="connection"
        title={player.state.connected ? player.account : player.connectionText}
        onClick={player.userMenu}
      >
        <i className={player.state.connected ? 'live' : ''} />
        <span>{player.connectionText}</span>
      </button>
      {player.settings.miniEnabled !== false ? (
        <button className="mini" title={tr('仅显示迷你播放器')} onClick={() => player.send('mini')}>
          <PictureInPicture2 />
        </button>
      ) : null}
    </header>
  )
})
