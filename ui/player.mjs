import { action, makeAutoObservable, observable, reaction } from 'mobx'
import { tr, setLanguage, songTitle } from './i18n.mjs'
import { newList, startPage, acceptPage, failPage, hasNextPage } from './paging.mjs'
import { defaultColor, normalizeHex, themeStyle } from './theme.mjs'
import { desktopPage, shortcutFromEvent, shortcutLabels } from './preferences.mjs'
import {
  bytes,
  credits,
  filterGroups,
  filterTracks,
  groupTracks,
  lyricWindow,
  maxMib,
  relatedTracks,
  sourceTracks,
  sortTracks,
  recentSearches,
  unique,
} from './music.mjs'

export const usernameLabel = (name) => (name === '飞牛用户' ? tr('飞牛用户') : name)
export const themeNames = { system: '跟随系统', light: '浅色', dark: '深色' }
export const sourceNames = { nas: '服务器', local: '本地', all: '全部' }
export const dockNames = { left: '任务栏左侧', right: '任务栏右侧', float: '桌面悬浮' }
export const playMode = { list: '列表循环', one: '单曲循环', shuffle: '随机播放' }
const nameMap = {
  home: '首页',
  likes: '我喜欢',
  recent: '最近播放',
  songs: '歌曲',
  albums: '专辑',
  artists: '歌手',
  settings: '设置',
  cache: '播放缓存',
  search: '搜索结果',
}
export const listTitles = { artist: '歌手', album: '专辑' }
export const sortable = { title: '歌曲', artist: '歌手', album: '专辑', duration: '时长' }
export const groupKey = (item) => item.key || JSON.stringify([item.scope, item.type, item.guid || item.name])
const batchSize = 100

// Each WebView owns one store. Native snapshots replace whole collections.
// Keep tracks plain so a clock tick never walks or proxies the music library.
export class PlayerStore {
  state = observable.object(
    {
      settings: { favorites: [], folders: [], files: [], maxMib: 5120 },
      library: [],
      queue: [],
      cached: [],
      history: [],
      lyrics: [],
      used: 0,
    },
    {},
    { deep: false },
  )
  loginType = 'fnos'
  address = ''
  username = ''
  removing = null
  position = observable.object(
    {
      ms: 0,
      duration: 0,
      playing: false,
      volume: 0.65,
      mode: 'list',
      lyricIndex: null,
      lyricProgress: 0,
    },
    {},
    { deep: false },
  )
  opacityDraft = null
  view = 'home'
  past = []
  future = []
  miniNav = false
  search = ''
  filter = ''
  primary = observable.object(newList(), {}, { deep: false })
  records = observable.object(newList(), {}, { deep: false })
  playlists = []
  playlistsFailed = false
  activeList = null
  kind = 'library'
  term = ''
  sequence = 0
  albumTab = false
  metadata = observable.map([], { deep: false })
  infoRequests = new Map()
  playWhenLoaded = false
  dialog = ''
  drawer = false
  fnid = ''
  loginError = ''
  quota = 5
  message = ''
  draft = ''
  selected = null
  queueOpen = false
  menu = null
  sort = ''
  direction = 1
  searchOpen = false
  searches = []
  searchTimer = null
  historyTimer = null
  selection = new Map()
  selecting = false
  selectingAll = false
  selectionAnchor = null
  colorPreview = null
  covers = observable.map()
  pending = new Set()
  recording = ''
  shortcutSetup = false
  volumeBefore = 0.65
  loaded = batchSize
  toastTimer = null
  pageReady = false
  near = new Set()
  focusTarget = ''
  scrollRevision = 0

  constructor(host = window) {
    this.host = host
    makeAutoObservable(
      this,
      {
        host: false,
        past: observable.shallow,
        future: observable.shallow,
        selection: observable.shallow,
        infoRequests: false,
        near: false,
        pending: false,
        toastTimer: false,
        searchTimer: false,
        historyTimer: false,
        selectionAnchor: false,
        sequence: false,
      },
      { deep: false, autoBind: true },
    )
  }

  mount() {
    const stop = [
      reaction(
        () =>
          desktopPage(
            {
              ...this.snapshot(),
              text: this.term,
              sort: this.sort,
              direction: this.direction,
              drawer: this.drawer,
              queueOpen: this.queueOpen,
            },
            this.settings.scope,
          ),
        (page) => {
          if (!this.pageReady || !page) return
          try {
            this.host.localStorage.setItem(this.pageKey(), JSON.stringify(page))
          } catch {}
        },
      ),
      reaction(
        () => this.dialog,
        (next, previous) => {
          if (previous === 'login' && this.state.navConnecting && !this.state.restoring)
            this.send('cancelLogin')
          if (previous !== 'themeColor') return
          this.colorPreview = null
          if (!next) this.focusTarget = '.color-entry'
        },
      ),
      reaction(
        () => this.settings.scope,
        () => {
          clearTimeout(this.historyTimer)
          try {
            const stored = JSON.parse(this.host.localStorage.getItem(this.searchKey()) || '[]')
            this.searches = Array.isArray(stored)
              ? stored.filter((t) => typeof t === 'string').slice(0, 8)
              : []
          } catch {
            this.searches = []
          }
        },
        { fireImmediately: true },
      ),
      reaction(
        () => this.settings.maxMib,
        (v) => {
          this.quota = v / 1024
        },
      ),
      reaction(
        () => [this.view, this.filter],
        () => {
          this.selectingAll = false
          this.loaded = batchSize
          this.scrollRevision++
        },
      ),
      reaction(
        () => [this.filter, this.sort, this.direction],
        () => {
          if (this.selectionAnchor) this.selectionAnchor.base = null
        },
      ),
      reaction(
        () => this.drawer || this.homeLyrics.length > 0,
        (value) => this.send('lyricsVisible', { value }),
      ),
      reaction(
        () => this.active?.id,
        (id) => {
          if (!id) this.drawer = false
        },
      ),
    ]
    this.host.receive = this.receive
    this.host.addEventListener('keydown', this.key)
    this.host.addEventListener('blur', this.cancelRecording)
    this.host.addEventListener('pointerdown', this.dismiss)
    this.send('ready')
    return () => {
      for (const dispose of stop) dispose()
      if (this.host.receive === this.receive) delete this.host.receive
      this.host.removeEventListener('keydown', this.key)
      this.host.removeEventListener('blur', this.cancelRecording)
      this.host.removeEventListener('pointerdown', this.dismiss)
      for (const timer of [this.toastTimer, this.searchTimer, this.historyTimer]) clearTimeout(timer)
      this.pictures?.disconnect()
      this.pictures = null
      this.near.clear()
    }
  }

  get blocked() {
    return this.drawer || this.queueOpen || !!this.dialog
  }

  closeMenu() {
    this.menu = null
  }

  setMiniNav(value) {
    this.miniNav = value
  }

  setSearchOpen(value) {
    this.searchOpen = value
  }

  setDialog(value) {
    this.dialog = value
  }

  setOpacityDraft(value) {
    this.opacityDraft = value
  }

  setQuota(value) {
    this.quota = value
  }

  setQueueOpen(value) {
    this.queueOpen = value
  }

  setSelecting(value) {
    this.selecting = value
  }

  setFilter(value) {
    this.filter = value
  }

  setColorPreview(value) {
    this.colorPreview = value
  }

  setFnid(value) {
    this.fnid = value
  }

  setAddress(value) {
    this.address = value
  }

  setUsername(value) {
    this.username = value
  }

  setDraft(value) {
    this.draft = value
  }

  toggleSort(field) {
    if (this.sort !== field) {
      this.sort = field
      this.direction = 1
    } else if (this.direction === 1) this.direction = -1
    else this.sort = ''
  }

  loadMore() {
    if (!this.canLoadMore) return
    if (this.canExpand) this.loaded += batchSize
    else this.loadPage()
  }

  observeCover(el, group) {
    this.pictures ??= new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (e.isIntersecting && e.target.isConnected) this.near.add(e.target)
          else this.near.delete(e.target)
        }
        this.requestPictures()
      },
      { rootMargin: '80px' },
    )
    el.group = group
    el.retried = false
    this.pictures.observe(el)
    return () => {
      this.near.delete(el)
      this.pictures?.unobserve(el)
    }
  }

  send(cmd, props = {}) {
    this.host.ipc?.postMessage(
      JSON.stringify({
        cmd,
        ...(cmd === 'write' ? { scope: this.settings.scope } : {}),
        ...props,
      }),
    )
  }

  get settings() {
    return this.state.settings
  }

  get server() {
    return this.settings.servers?.find((item) => item.scope === this.settings.scope)
  }

  get navidrome() {
    return this.server?.kind === 'navidrome'
  }

  get fnRole() {
    if (!this.state.connected || this.navidrome) return ''
    if (this.state.deleteAccess === 'allowed') return tr('管理员')
    if (this.state.deleteAccess === 'adminOnly') return tr('普通成员')
    return tr('权限未知')
  }

  get serverLabel() {
    return this.navidrome ? 'Navidrome' : tr('飞牛音乐')
  }

  get account() {
    const name = usernameLabel(this.settings.username)
    return this.server ? this.server.address + ' · ' + name : name
  }

  get connectionText() {
    if (this.state.restoring) return tr('正在恢复连接')
    if (this.state.checking) return tr('正在验证账号')
    if (this.state.connecting) return tr('等待登录')
    if (!this.state.connected) return tr('连接服务器')
    return this.settings.servers?.length > 1
      ? this.account.replace(/^https?:\/\//, '')
      : usernameLabel(this.settings.username)
  }

  get updateBusy() {
    return ['checking', 'downloading'].includes(this.state.update?.state)
  }

  get updateStatus() {
    if (!this.state.update?.enabled) return tr('本地开发版未配置 GitHub 更新源')
    return {
      idle: tr('从 GitHub Releases 检查正式版'),
      checking: tr('正在检查更新…'),
      failed: tr('未能检查更新，请稍后重试'),
      current: tr('已是最新版本'),
      available: tr('新版本 {version} 可用', { version: this.state.update.latest }),
      downloading: tr('正在下载并校验更新…'),
      retry: tr('更新未完成，请重试或手动安装。'),
    }[this.state.update.state]
  }

  get opacity() {
    return this.opacityDraft ?? this.settings.opacity
  }

  get remote() {
    return this.primary.items
  }

  get busy() {
    return this.primary.pending > 0
  }

  get selectedTracks() {
    return [...this.selection.values()]
  }

  get savedColor() {
    return normalizeHex(this.settings.themeColor) ?? defaultColor
  }

  get themeColor() {
    return this.colorPreview ?? this.savedColor
  }

  get palette() {
    return themeStyle(this.themeColor)
  }

  get active() {
    return this.state.current
  }

  get homeLyrics() {
    return this.view === 'home' && this.active ? lyricWindow(this.state.lyrics, this.position.lyricIndex) : []
  }

  get favorites() {
    return new Set(this.settings.favorites)
  }

  liked(t) {
    return t?.path ? this.favorites.has(t.id) : t?.favorite
  }

  get available() {
    return new Set(this.state.cached.map((t) => t.id))
  }

  get source() {
    return this.settings.musicSource || 'all'
  }

  get showLocal() {
    return this.source !== 'nas'
  }

  get showNas() {
    return this.source !== 'local'
  }

  get localSongs() {
    return this.showLocal ? this.state.library : []
  }

  get offlineSongs() {
    return this.showNas ? this.state.cached : []
  }

  get history() {
    return sourceTracks(this.state.history, this.source)
  }

  get libraryBase() {
    return [...this.localSongs, ...(!this.state.connected ? this.offlineSongs : [])]
  }

  get catalog() {
    return ['songs', 'albums', 'artists'].includes(this.view)
  }

  get detail() {
    return this.view === 'related'
  }

  get relatedNas() {
    return this.detail && !!this.activeList?.scope && this.activeList.scope === this.settings.scope
  }

  get inCloud() {
    return (
      this.relatedNas ||
      this.view === 'nas' ||
      (this.showNas && (this.catalog || ['search', 'likes', 'recent'].includes(this.view)))
    )
  }

  get groupPage() {
    return ['albums', 'artists'].includes(this.view) || this.albumTab
  }

  get artistPage() {
    return this.detail && this.activeList.type === 'artist'
  }

  get activeNav() {
    return this.detail ? this.activeList.type + 's' : this.view
  }

  get title() {
    return this.activeList?.name || tr(nameMap[this.view])
  }

  get cap() {
    return this.settings.maxMib * 1048576
  }

  get capPercent() {
    return Math.min(100, (100 * this.state.used) / Math.max(this.cap, 1))
  }

  get maxVal() {
    return maxMib(this.quota)
  }

  get willEvict() {
    return this.maxVal !== null ? Math.max(0, this.state.used - this.maxVal * 1048576) : 0
  }

  get trackList() {
    const st = this.state
    let list = []
    switch (this.view) {
      case 'songs':
        list = [...this.libraryBase, ...this.remote]
        break
      case 'cache':
        list = st.cached
        break
      case 'likes':
        list = unique([
          ...this.localSongs.filter(this.liked),
          ...this.offlineSongs.filter(this.liked),
          ...this.remote,
        ])
        break
      case 'recent':
        list = unique([...this.history, ...this.remote])
        break
      case 'nas':
        list = st.connected ? this.remote : []
        break
      case 'related': {
        const item = this.activeList
        if (!item.scope) list = relatedTracks(st.library, item)
        else if (this.relatedNas) {
          if (st.connected && item.guid && this.remote.length) list = this.remote
          else {
            // Offline and older cache entries may not have a GUID. Keep only
            // exact credits, never a song whose title merely contains the name.
            const known = st.connected
              ? [item.track, ...st.history, ...st.queue, ...this.remote].filter(Boolean)
              : []
            list = relatedTracks(unique([...st.cached, ...known.filter((t) => t.scope === item.scope)]), item)
          }
        }
        break
      }
      case 'search':
        list = unique([
          ...filterTracks([...this.localSongs, ...this.offlineSongs], this.term),
          ...this.remote,
        ])
        break
      case 'home':
        list = unique([...this.history, ...this.localSongs, ...this.offlineSongs]).slice(0, 7)
        break
    }
    return list
  }

  get localAlbum() {
    return this.detail && !this.artistPage && !this.activeList.scope
  }

  get rows() {
    return sortTracks(
      filterTracks(this.trackList, this.albumTab ? '' : this.filter),
      this.sort || (this.localAlbum ? 'trackNumber' : ''),
      this.direction,
    )
  }

  get searchGroups() {
    if (this.view !== 'search' || !this.term) return []
    const matches = (item) => item.name?.toLowerCase().includes(this.term.toLowerCase())
    const groups = (type) => groupTracks(this.trackList, type).filter(matches).slice(0, 3)
    return [
      ...groups('artist'),
      ...groups('album'),
      ...this.playlists
        .filter(matches)
        .slice(0, 3)
        .map((item) => ({ ...item, type: 'playlist' })),
    ]
  }

  selectable(track) {
    return !track.path && track.scope === this.settings.scope
  }

  picking(track) {
    return this.selecting && this.selectable(track)
  }

  get selectableRows() {
    return this.rows.filter(this.selectable)
  }

  get selectionHasMore() {
    return this.inCloud && !!(this.primary.pending || this.primary.failed || hasNextPage(this.primary))
  }

  get canSelect() {
    return (
      this.state.connected &&
      !this.groupPage &&
      (this.selecting || this.rows.some(this.selectable) || this.selectionHasMore)
    )
  }

  get selectAllState() {
    const tracks = this.selectableRows
    if (!tracks.some((t) => this.selection.has(t.id))) return 'false'
    return !this.selectionHasMore && tracks.every((t) => this.selection.has(t.id)) ? 'true' : 'mixed'
  }

  get selectAllLabel() {
    if (this.selectingAll) return tr('停止全选')
    const all = this.selectAllState === 'true'
    if (this.filter.trim()) return all ? tr('取消全选筛选结果') : tr('全选筛选结果')
    return all ? tr('取消全选') : tr('全选')
  }

  get queueIds() {
    return new Set(this.state.queue.map((t) => t.id))
  }

  enrich(item) {
    const info = this.metadata.get(groupKey(item))
    if (!info) return item
    const result = { ...item }
    for (const [key, value] of Object.entries(info)) {
      if (value != null && value !== '' && (!Array.isArray(value) || value.length)) result[key] = value
    }
    return result
  }

  get localGroups() {
    if (!['albums', 'artists'].includes(this.view)) return []
    return groupTracks(this.libraryBase, this.view === 'albums' ? 'album' : 'artist')
  }

  get derivedAlbums() {
    return this.artistPage ? groupTracks(this.trackList, 'album') : []
  }

  get albumList() {
    return this.records.items.length ? this.records.items : this.derivedAlbums
  }

  get groups() {
    if (!this.groupPage) return []
    const list = this.albumTab ? this.albumList : [...this.localGroups, ...this.remote]
    return filterGroups(list.map(this.enrich), this.filter)
  }

  get profile() {
    if (!this.detail) return null
    const item = this.enrich(this.activeList)
    const first = this.trackList[0] || item.track
    const fromNas = this.relatedNas && this.state.connected && item.guid
    const count = fromNas ? this.primary.total || item.count : this.trackList.length
    const albumCount = fromNas ? this.records.total || item.albumCount : null
    return {
      ...item,
      count: count ?? this.trackList.length,
      albumCount: albumCount ?? this.derivedAlbums.length,
      coverKey: item.coverKey || first?.id,
      year: first?.year,
      artists: credits(item, 'artist').length
        ? credits(item, 'artist')
        : first
          ? credits(first.albumArtist ? { artist: first.albumArtist } : first, 'artist')
          : [],
    }
  }

  get entries() {
    return this.groupPage ? this.groups : this.rows
  }

  get shown() {
    return this.entries.slice(0, this.loaded)
  }

  get currentList() {
    return this.albumTab ? this.records : this.primary
  }

  get loading() {
    return this.currentList.pending > 0
  }

  get loadFailed() {
    return this.currentList.failed > 0
  }

  get canExpand() {
    return this.shown.length < this.entries.length
  }

  get canLoadMore() {
    return (
      !this.drawer &&
      !this.dialog &&
      (this.canExpand ||
        (this.inCloud &&
          this.state.connected &&
          !this.loading &&
          !this.loadFailed &&
          hasNextPage(this.currentList)))
    )
  }

  get listCount() {
    if (this.filter) return this.entries.length
    if (this.catalog) {
      const localCount = this.groupPage ? this.localGroups.length : this.libraryBase.length
      // Navidrome returns one extra record instead of a total.
      if (this.navidrome && hasNextPage(this.primary)) return localCount + this.primary.received + '+'
      return localCount + this.primary.total
    }
    return this.entries.length
  }

  get localAvailable() {
    return this.localSongs.length + this.offlineSongs.length
  }

  isCurrent(t) {
    return t.id === this.active?.id
  }

  note(m) {
    this.message = m
    clearTimeout(this.toastTimer)
    this.toastTimer = setTimeout(
      action(() => {
        this.message = ''
      }),
      4500,
    )
  }

  request(type, arg = '', p = 1) {
    if (!this.state.connected || !startPage(this.primary, p, ++this.sequence)) return
    this.kind = type
    this.term = arg
    this.send('list', { kind: type, q: arg, page: p, serial: this.primary.serial })
  }

  requestPlaylists() {
    this.playlistsFailed = false
    if (this.state.connected && this.showNas) this.send('list', { kind: 'playlists', serial: 0 })
  }

  requestInfo(item) {
    if (!item.guid || !this.state.connected || item.scope !== this.settings.scope) return
    const key = groupKey(item)
    if (this.metadata.has(key) || [...this.infoRequests.values()].includes(key)) return
    const id = ++this.sequence
    this.infoRequests.set(id, key)
    this.send('list', { kind: item.type + 'Info', q: item.guid, serial: id })
  }

  requestAlbums(p = 1) {
    if (!this.relatedNas || !this.state.connected || !this.activeList.guid) return
    if (!startPage(this.records, p, ++this.sequence)) return
    this.send('list', { kind: 'artistAlbums', q: this.activeList.guid, page: p, serial: this.records.serial })
  }

  setAlbumTab(value) {
    this.albumTab = value
    this.filter = ''
    this.loaded = batchSize
    if (value && !this.records.page && !this.records.failed) this.requestAlbums()
  }

  loadPage() {
    const list = this.currentList
    const next = list.failed || list.page + 1
    if (this.albumTab) this.requestAlbums(next)
    else this.request(this.kind, this.term, next)
  }

  refresh(manual = false) {
    if (manual && this.catalog && this.showLocal) this.send('rescan')
    if (manual) {
      this.playWhenLoaded = false
      this.resetSelection()
    }
    if (!this.inCloud || !this.state.connected) return
    if (this.catalog) this.request(this.view === 'songs' ? 'library' : this.view)
    if (this.relatedNas) {
      if (manual) this.metadata.delete(groupKey(this.activeList))
      this.requestInfo(this.activeList)
      this.request(this.kind, this.term)
      if (this.albumTab) this.requestAlbums()
    }
    if (this.view === 'nas') {
      this.requestPlaylists()
      this.request(this.kind, this.term)
    }
    if (this.view === 'search' && this.search.trim()) this.request('search', this.search.trim())
    if (this.view === 'likes') this.request('favorites')
    if (this.view === 'recent') this.request('history')
  }

  snapshot() {
    return {
      page: this.view,
      list: this.activeList,
      type: this.kind,
      q: this.term,
      text: this.search,
      albumTab: this.albumTab,
      filter: this.filter,
    }
  }

  pageKey() {
    return 'rmusic.lastPage.' + (this.settings.scope || 'local')
  }

  restorePage() {
    this.pageReady = true
    let saved
    try {
      saved = desktopPage(JSON.parse(this.host.localStorage.getItem(this.pageKey())), this.settings.scope)
    } catch {
      return
    }
    if (!saved) return
    this.search = saved.text
    this.go(saved.page, saved.list, saved.type, true, saved.list?.name)
    if (saved.albumTab) this.setAlbumTab(true)
    this.filter = saved.filter
    this.sort = saved.sort
    this.direction = saved.direction
    this.drawer = saved.drawer && !!this.active
    this.queueOpen = saved.queueOpen
  }

  go(target, item = null, type = 'library', remember = true, arg = '') {
    this.recordShortcut('')
    clearTimeout(this.searchTimer)
    this.searchOpen = false
    this.queueOpen = false
    this.menu = null
    this.sort = ''
    this.resetSelection()
    if (remember && (this.view !== target || ['nas', 'related'].includes(target))) {
      this.past.push(this.snapshot())
      this.future = []
    }
    this.view = target
    this.activeList = item
    this.albumTab = false
    Object.assign(this.records, newList())
    Object.assign(this.primary, newList())
    this.playWhenLoaded = false
    this.kind = type
    this.term = target === 'search' ? this.search.trim() : item?.guid || arg
    this.drawer = false
    this.dialog = ''
    if (target !== 'search') this.search = ''
    this.filter = ''
    this.loaded = batchSize
    this.scrollRevision++
    if (this.inCloud) this.refresh()
  }

  back(forward = false) {
    const a = forward ? this.future : this.past,
      b = forward ? this.past : this.future
    if (!a.length) return
    b.push(this.snapshot())
    const old = a.pop()
    this.search = old.text
    this.go(old.page, old.list, old.type, false, old.q)
    if (old.albumTab) this.setAlbumTab(true)
    this.filter = old.filter
  }

  clearSearch() {
    clearTimeout(this.searchTimer)
    clearTimeout(this.historyTimer)
    this.search = ''
    if (this.view === 'search') this.back()
  }

  addToSet(item) {
    const ids = this.selected ? [this.selected.id] : [...this.selection.keys()]
    this.send('write', { kind: 'add', ids, guid: item.guid })
    this.dialog = ''
  }

  searchKey() {
    return 'rmusic.search.' + (this.settings.scope || 'local')
  }

  storeSearches(terms) {
    this.searches = terms
    try {
      this.host.localStorage.setItem(this.searchKey(), JSON.stringify(terms))
    } catch {}
  }

  repeatSearch(text) {
    this.search = text
    this.runSearch()
  }

  runSearch(remember = true) {
    clearTimeout(this.searchTimer)
    clearTimeout(this.historyTimer)
    const query = this.search.trim()
    if (!query) return this.clearSearch()
    if (this.view !== 'search' || this.term !== query) this.go('search')
    this.searchOpen = false
    const save = () => this.storeSearches(recentSearches(this.searches, query))
    if (remember) save()
    else this.historyTimer = setTimeout(save, 1200)
  }

  searchInput(event) {
    this.search = event.target.value
    clearTimeout(this.searchTimer)
    clearTimeout(this.historyTimer)
    if (!event.nativeEvent.isComposing) this.searchTimer = setTimeout(() => this.runSearch(false), 320)
  }

  resetSelection() {
    this.selecting = false
    this.selectingAll = false
    this.selectionAnchor = null
    this.selection.clear()
    if (this.dialog === 'deleteTracks') this.dialog = ''
  }

  applySelection(tracks, checked, base = this.selection) {
    const next = new Map(base)
    for (const track of tracks) {
      if (checked) next.set(track.id, track)
      else next.delete(track.id)
    }
    this.selection = next
  }

  selectTrack(track, event) {
    if (!this.picking(track)) return
    // Capture the click before a cover, title or credit can play or navigate.
    event.stopPropagation()
    this.selectingAll = false
    if (event.shiftKey && this.selectionAnchor) {
      const tracks = this.selectableRows
      const start = tracks.findIndex((t) => t.id === this.selectionAnchor.id)
      const end = tracks.findIndex((t) => t.id === track.id)
      if (start >= 0 && end >= 0) {
        // Rebuild from the original picks so reversing or shortening a range
        // keeps unrelated selections, including songs hidden by a filter.
        const base = (this.selectionAnchor.base ??= new Map(this.selection))
        const range = tracks.slice(Math.min(start, end), Math.max(start, end) + 1)
        this.applySelection(range, base.has(this.selectionAnchor.id), base)
        return
      }
    }
    this.selectionAnchor = { id: track.id }
    if (this.selection.has(track.id)) this.selection.delete(track.id)
    else this.selection.set(track.id, track)
  }

  toggleSelectAll() {
    if (this.selectingAll) {
      this.selectingAll = false
      return
    }
    this.setAllSelected(this.selectAllState !== 'true')
  }

  setAllSelected(checked) {
    // Commit once, after the whole filtered list is known. The rendered slice
    // only covers the first few rows, and the server can still have more pages.
    this.selectingAll = checked && this.selectionHasMore
    if (this.selectingAll) {
      if (!this.busy) this.loadPage()
      return
    }
    this.selectionAnchor = null
    this.applySelection(this.selectableRows, checked)
  }

  pageLoadFailed() {
    this.playWhenLoaded = false
    if (this.selectingAll) {
      this.selectingAll = false
      this.note(tr('全选未完成，已保留原来的选择，请重试'))
    }
  }

  context(event, track) {
    const rect = event.currentTarget.getBoundingClientRect()
    const x = event.type === 'click' ? rect.right : event.clientX
    const y = event.type === 'click' ? rect.bottom : event.clientY
    this.menu = { track, x, y }
  }

  queueEdit(change) {
    this.playWhenLoaded = false
    this.send('queue', change)
  }

  queuePlay(t) {
    this.playWhenLoaded = false
    if (this.isCurrent(t)) this.send('toggle')
    else this.send('play', { id: t.id })
  }

  dismiss(event) {
    if (!event.target.closest('.track-menu')) this.menu = null
    if (!event.target.closest('form.search')) this.searchOpen = false
  }

  showRelated(track, type, credit) {
    const item = { ...credit, type, scope: track.scope || '', track: track.id ? track : undefined }
    this.openGroup(item)
  }

  openGroup(item) {
    const current = this.activeList
    if (
      this.view === 'related' &&
      current.type === item.type &&
      current.scope === item.scope &&
      current.guid === item.guid &&
      current.name === item.name &&
      current.albumArtist === item.albumArtist
    ) {
      this.drawer = false
      this.setAlbumTab(false)
      return
    }
    this.go('related', item, item.guid ? item.type : 'search', true, item.name)
  }

  play(t, event) {
    // A double-click also dispatches two clicks on the button underneath.
    if (event?.detail > 1) return
    this.playWhenLoaded = false
    if (this.isCurrent(t)) {
      this.send('toggle')
      return
    }
    this.send('play', { id: t.id, queue: this.rows.map((r) => r.id) })
  }

  playAll(event) {
    if (event?.detail > 1) return
    if (this.detail && (hasNextPage(this.primary) || this.primary.failed)) {
      this.playWhenLoaded = true
      if (!this.busy) this.request(this.kind, this.term, this.primary.failed || this.primary.page + 1)
      return
    }
    this.playWhenLoaded = false
    if (this.rows.length) this.send('play', { id: this.rows[0].id, queue: this.rows.map((t) => t.id) })
  }

  details() {
    if (!this.active) return
    this.drawer = !this.drawer
  }

  chooseServerType(type) {
    this.loginType = type
    this.loginError = ''
  }

  confirmRemoveServer(item) {
    this.removing = item
    this.dialog = 'removeServer'
  }

  login(profile) {
    this.loginError = ''
    this.loginType = profile?.kind || 'fnos'
    this.fnid = profile?.kind === 'fnos' ? profile.address : ''
    this.address = profile?.kind === 'navidrome' ? profile.address : ''
    this.username = profile?.username || ''
    this.dialog = 'login'
  }

  switchFnAccount(profile) {
    this.fnid = profile.address
    this.send('connect', { id: profile.address })
  }

  connect(event) {
    this.loginError = ''
    if (this.loginType === 'navidrome') {
      const field = event.currentTarget.elements.password
      this.send('connectNavidrome', {
        address: this.address.trim(),
        username: this.username.trim(),
        password: field.value,
      })
      field.value = ''
      return
    }
    const id = this.fnid.trim()
    if (!/^[\w-]{1,64}$/.test(id)) {
      this.loginError = tr('请填写飞牛 ID，无需输入网址和密码')
      return
    }
    this.send('connect', { id })
    this.dialog = ''
  }

  userMenu() {
    if (this.state.connecting && !this.state.navConnecting) return this.send('connect')
    if (!this.settings.servers?.length) return this.login()
    if (this.view !== 'settings') this.go('settings')
    this.focusTarget = '#servers'
  }

  options(key, value) {
    this.send('options', { [key]: value })
  }

  toggleHotkeys() {
    this.recordShortcut('')
    // Keep the editor available if Windows rejects one of the initial bindings.
    this.shortcutSetup = !this.settings.hotkeys
    this.options('hotkeys', this.shortcutSetup)
  }

  recordShortcut(action) {
    if (action === this.recording) return
    this.recording = action
    this.send('recordShortcut', { value: !!action })
  }

  cancelRecording() {
    this.recordShortcut('')
  }

  finishShortcut(chord) {
    const action = this.recording
    if (!action) return
    if (!chord)
      return this.note(tr('请用 Ctrl 或 Alt 搭配字母、数字、空格或方向键，也可以使用功能键（F12 除外）'))
    const existing = Object.keys(shortcutLabels).find((key) => this.settings.shortcuts[key] === chord)
    if (existing && existing !== action)
      return this.note(tr('该组合键已用于「{action}」', { action: tr(shortcutLabels[existing]) }))
    this.recordShortcut('')
    if (!existing) this.options('shortcuts', { ...this.settings.shortcuts, [action]: chord })
  }

  applyColor(value) {
    if (value !== this.savedColor) {
      this.state.settings = { ...this.settings, themeColor: value }
      this.options('themeColor', value)
    }
    this.dialog = ''
  }

  commitOpacity(event) {
    this.opacityDraft = Number(event.target.value)
    this.options('opacity', this.opacityDraft)
  }

  changeVolume(v) {
    this.position.volume = v
    this.send('volume', { value: v })
  }

  mute() {
    if (this.position.volume > 0) {
      this.volumeBefore = this.position.volume
      this.changeVolume(0)
    } else this.changeVolume(this.volumeBefore)
  }

  manage(type, t) {
    this.selected = t
    this.draft = type === 'rename' ? this.activeList.name : ''
    this.dialog = type
    if (type === 'add') this.requestPlaylists()
  }

  deleteLabel(t) {
    if (this.state.deleting && (!t || this.state.deleting.includes(t.id))) return tr('正在删除…')
    if (this.state.connected && (!t || t.scope === this.settings.scope)) {
      if (this.state.deleteAccess === 'adminOnly')
        return t ? tr('删除歌曲（仅管理员）') : tr('批量删除（仅管理员）')
      if (this.state.deleteAccess !== 'allowed')
        return t ? tr('删除歌曲（权限未知）') : tr('批量删除（权限未知）')
    }
    return t ? tr('删除歌曲') : tr('批量删除')
  }

  deleteUnavailable(t) {
    if (this.navidrome || t.path) return tr('此服务器不支持删除原文件')
    if (this.state.deleting) return tr('正在删除歌曲，请稍候')
    if (!this.state.connected || t.scope !== this.settings.scope) return tr('请先连接对应的飞牛账号')
    if (this.state.deleteAccess === 'adminOnly') return tr('仅飞牛音乐管理员可删除原文件，请在设置中切换账号')
    if (this.state.deleteAccess !== 'allowed') return tr('无法确认飞牛音乐管理员权限，请重新登录')
    if (t.isCue) return tr('CUE 分轨可能共用同一个原文件，无法单独删除')
    if (!/^[\w-]+$/.test(t.guid || '')) return tr('这首歌曲没有可单独删除的飞牛原文件')
    return ''
  }

  get batchDeleteReason() {
    if (this.selectingAll) return tr('正在读取歌曲')
    if (!this.selection.size) return tr('请先选择歌曲')
    for (const track of this.selectedTracks) {
      const reason = this.deleteUnavailable(track)
      if (reason) return songTitle(track.title) + ' · ' + reason
    }
    return ''
  }

  forgetTracks(ids) {
    const removedIds = new Set(ids)
    this.playWhenLoaded = false
    this.selectingAll = false
    this.selectionAnchor = null
    const before = this.selection.size
    for (const id of ids) {
      this.selection.delete(id)
      this.covers.delete(id)
    }
    if (this.selection.size !== before) {
      if (this.dialog === 'deleteTracks') this.dialog = ''
      if (!this.selection.size) this.resetSelection()
    }
    if (removedIds.has(this.menu?.track.id)) this.menu = null
    if (removedIds.has(this.selected?.id)) {
      this.selected = null
      if (['deleteTrack', 'add', 'remove'].includes(this.dialog)) this.dialog = ''
    }
    // Group links may retain the originating track as a temporary offline fallback.
    for (const entry of [this.snapshot(), ...this.past, ...this.future]) {
      if (removedIds.has(entry.list?.track?.id)) delete entry.list.track
    }
    const kept = this.primary.items.filter((t) => !removedIds.has(t.id))
    const removed = this.primary.items.length - kept.length
    this.primary.items = kept
    this.primary.total = Math.max(0, this.primary.total - removed)
    this.primary.received = Math.max(0, this.primary.received - removed)
    this.metadata.clear()
    this.infoRequests.clear()
    if (!this.state.connected) return
    if (this.view !== 'nas') this.requestPlaylists()
    if (this.inCloud) {
      // Deletion changes page boundaries, including an outstanding next page.
      this.primary.pending = 0
      Object.assign(this.records, newList())
      this.refresh()
    }
  }

  saveSet() {
    if (this.draft.trim()) {
      this.send('write', { kind: this.dialog, guid: this.activeList?.guid, arg: this.draft })
      this.dialog = ''
    }
  }

  applyCap() {
    if (this.maxVal === null) return
    if (this.willEvict > 0 && this.dialog !== 'quota') {
      this.dialog = 'quota'
      return
    }
    this.send('cache', { maxMiB: this.maxVal })
    this.dialog = ''
  }

  approve() {
    if (this.dialog === 'quota') this.applyCap()
    else if (this.dialog === 'clear') this.send('clearCache')
    else if (this.dialog === 'move') this.send('selectCache')
    else if (this.dialog === 'remove')
      this.send('write', { kind: 'remove', id: this.selected.id, guid: this.activeList.guid })
    else if (this.dialog === 'disconnect') this.send('disconnect')
    else if (this.dialog === 'removeServer') this.send('removeServer', { id: this.removing.scope })
    else if (this.dialog === 'clearQueue') this.queueEdit({ op: 'clear' })
    else if (this.dialog === 'deleteTrack' && this.selected && !this.deleteUnavailable(this.selected))
      this.send('deleteTrack', { id: this.selected.id, confirmed: true })
    else if (this.dialog === 'deleteTracks' && !this.batchDeleteReason)
      this.send('deleteTracks', {
        scope: this.settings.scope,
        ids: [...this.selection.keys()],
        confirmed: true,
      })
    else if (this.dialog === 'delete') this.send('write', { kind: 'delete', guid: this.activeList.guid })
    this.dialog = ''
  }

  confirmation(dialog) {
    return {
      clear: [
        tr('清理播放缓存'),
        tr('将删除本机缓存的歌曲，正在播放的文件会保留。本地音乐和 NAS 上的文件不受影响。'),
      ],
      move: [
        tr('选择新的缓存目录'),
        tr('应用将在所选目录下建立独立缓存。旧目录的文件将保留，切回原目录即可继续使用。'),
      ],
      quota: [
        tr('调整缓存上限'),
        tr('预计按写入顺序清理至少 {size} 缓存。正在播放的文件将在释放后处理。', {
          size: bytes(this.willEvict),
        }),
      ],
      remove: [tr('移出歌单'), tr('将这首歌从歌单移除，原文件会保留。')],
      deleteTrack: [
        tr('永久删除歌曲？'),
        tr(
          '将删除「{song}」在飞牛上的原始音乐文件和本机播放缓存，所有使用此文件的歌单都会受影响。此操作无法撤销。',
          { song: this.selected?.title + ' · ' + this.selected?.artist },
        ),
      ],
      deleteTracks: [
        tr('永久删除这 {count} 首歌曲？', { count: this.selection.size }),
        tr('将删除下列歌曲的飞牛原文件和本机播放缓存，所有引用这些文件的歌单都会受影响。此操作无法撤销。'),
      ],
      clearQueue: [tr('清空播放队列'), tr('将停止播放并移除队列中的所有歌曲。曲库和原文件会保留。')],
      delete: [
        tr('删除歌单'),
        tr('将从服务器永久删除歌单「{name}」。此操作无法撤销，歌曲文件会保留。', {
          name: this.activeList?.name,
        }),
      ],
      removeServer: [
        tr('移除服务器？'),
        tr('将移除 {address} 的登录信息，保留缓存和服务器上的音乐文件。', {
          address: this.removing?.address,
        }),
      ],
      disconnect: [
        tr('断开当前连接'),
        tr('将删除此账号在本机保存的登录信息并停止自动连接。已缓存的曲目仍可播放。'),
      ],
    }[dialog]
  }

  key(e) {
    if (this.recording) {
      if (e.key === 'Tab') return this.recordShortcut('')
      e.preventDefault()
      if (e.key === 'Escape') return this.recordShortcut('')
      if (e.repeat || ['Control', 'Alt', 'Shift', 'Meta'].includes(e.key)) return
      return this.finishShortcut(shortcutFromEvent(e))
    }
    if (e.isComposing) return
    if (e.key === 'Escape') {
      if (this.menu) this.menu = null
      else if (this.dialog) this.dialog = ''
      else if (this.queueOpen) {
        this.queueOpen = false
        this.host.document.querySelector('.transport [aria-expanded]')?.focus({ preventScroll: true })
      } else if (this.drawer) {
        this.drawer = false
        this.host.document.querySelector('.detail-toggle')?.focus({ preventScroll: true })
      } else if (this.searchOpen) this.searchOpen = false
      else if (this.selecting) this.resetSelection()
      else this.back()
      return
    }
    if (e.altKey || e.metaKey || e.shiftKey) return
    if (e.ctrlKey && e.key.toLowerCase() === 'k' && !this.dialog) {
      e.preventDefault()
      this.queueOpen = false
      this.drawer = false
      this.focusTarget = 'form.search input'
      return
    }
    if (['INPUT', 'TEXTAREA', 'BUTTON', 'SELECT'].includes(e.target.tagName) || this.dialog || this.menu)
      return
    if (!e.ctrlKey && e.code === 'Space') {
      e.preventDefault()
      this.send('toggle')
    }
    if (e.ctrlKey && e.code === 'ArrowRight') this.send('next')
    if (e.ctrlKey && e.code === 'ArrowLeft') this.send('prev')
  }

  coverFallback(event) {
    const img = event.currentTarget
    const id = img.dataset.track
    if (id && img.getAttribute('src') === this.covers.get(id) && !img.retried) {
      img.retried = true
      this.covers.delete(id)
      this.requestPictures()
    }
    if (img.getAttribute('src') !== '/cover-fallback.svg') img.src = '/cover-fallback.svg'
  }

  requestPictures() {
    for (const el of this.near) {
      const item = el.group
      if (
        item &&
        this.infoRequests.size < 2 &&
        (item.count == null ||
          !item.coverKey ||
          (item.type === 'artist' ? item.albumCount == null : !credits(item, 'artist').length))
      ) {
        this.requestInfo(item)
      }
      const id = el.dataset.track
      if (id && this.pending.size < 3 && !this.covers.has(id) && !this.pending.has(id)) {
        this.pending.add(id)
        this.send('cover', { id })
      }
    }
  }

  updateState(data) {
    const settings = data.settings ?? this.settings
    const connected = data.connected ?? this.state.connected
    const justConnected = !this.state.connected && connected
    const sourceChanged = this.source !== (settings.musicSource || 'all')
    const accountChanged = this.settings.scope !== settings.scope
    if (justConnected) {
      for (const id of Array.from(this.covers.keys())) {
        if ((id.startsWith('nas:') || id.startsWith('art:')) && !this.covers.get(id)) this.covers.delete(id)
      }
      queueMicrotask(this.requestPictures)
    }
    if (accountChanged || (this.state.connected && !connected) || sourceChanged) {
      Object.assign(this.primary, newList())
      Object.assign(this.records, newList())
      this.playlists = []
      this.playlistsFailed = false
      this.playWhenLoaded = false
      this.infoRequests.clear()
      this.metadata.clear()
      this.resetSelection()
      this.menu = null
    }
    if (accountChanged && this.settings.scope) {
      if (this.dialog !== 'login') this.dialog = ''
      this.selected = null
      this.past = []
      this.future = []
      if (this.activeList?.scope || this.view === 'nas') this.go('home', null, 'library', false)
    }
    if (data.settings) {
      if (this.settings.resolvedLanguage !== settings.resolvedLanguage) this.message = ''
      setLanguage(settings)
    }
    Object.assign(this.state, data)
    if ('light' in data) this.host.document.documentElement.dataset.theme = data.light ? 'light' : 'dark'
    if (settings.opacity === this.opacityDraft) this.opacityDraft = null
    if ((justConnected || sourceChanged || accountChanged) && this.inCloud) this.refresh()
    if (justConnected || sourceChanged || accountChanged) this.requestPlaylists()
  }

  receive(event, data) {
    switch (event) {
      case 'sync':
        this.updateState(data)
        if (!this.pageReady) this.restorePage()
        break
      case 'patch':
        this.updateState(data)
        break
      case 'settings':
      case 'light':
        this.updateState({ [event]: data })
        break
      case 'favorites':
        this.state.settings = { ...this.state.settings, favorites: data }
        break
      case 'queue':
        this.state.queue = data
        break
      case 'resetCovers':
        this.pending.clear()
        this.covers.clear()
        queueMicrotask(this.requestPictures)
        break
      case 'time':
        Object.assign(this.position, data)
        break
      case 'sessionLock':
        this.playWhenLoaded = false
        break
      case 'recordedShortcut':
        this.finishShortcut(data)
        break
      case 'tracksDeleted':
        this.forgetTracks(data)
        break
      case 'lyrics':
      case 'picture':
        this.state[event] = data
        break
      case 'cover': {
        const [id, url] = data
        this.pending.delete(id)
        if (this.covers.size >= 256) {
          const visible = new Set(Array.from(this.near, (el) => el.dataset.track))
          const oldest = Array.from(this.covers.keys()).find((k) => !visible.has(k))
          if (oldest) this.covers.delete(oldest)
        }
        this.covers.set(id, url)
        this.requestPictures()
        break
      }
      case 'update':
        this.state.update = data
        if (data.state === 'available' && this.state.update.latest)
          this.note(tr('新版本 {version} 可用', { version: data.latest }))
        break
      case 'notice':
        this.note(data)
        break
      case 'signInRequired':
        this.login(data)
        break
      case 'loginFailed':
        this.loginError = data
        if (this.dialog !== 'login') {
          this.loginType = 'fnos'
          if (!this.fnid) this.fnid = this.settings.fnId || ''
        }
        this.dialog = 'login'
        break
      case 'connected':
        this.loginError = ''
        if (this.dialog === 'login') this.dialog = ''
        if (!this.showNas) this.options('musicSource', 'all')
        this.go('songs')
        break
      case 'remoteError': {
        const { serial, message } = data
        if (serial === 0) this.playlistsFailed = true
        else if (failPage(this.primary, serial, message)) this.pageLoadFailed()
        else if (this.infoRequests.has(serial)) {
          const key = this.infoRequests.get(serial)
          this.infoRequests.delete(serial)
          this.metadata.set(key, null)
          this.requestPictures()
        } else failPage(this.records, serial, message)
        break
      }
      case 'remote':
        if (data.kind === 'playlists') {
          this.playlistsFailed = false
          if (this.showNas) this.playlists = data.items
          return
        }
        if (data.kind === 'artistInfo' || data.kind === 'albumInfo') {
          const key = this.infoRequests.get(data.serial)
          if (!key) return
          this.infoRequests.delete(data.serial)
          this.metadata.set(key, data.items[0] || null)
          queueMicrotask(this.requestPictures)
          return
        }
        if (data.kind === 'artistAlbums') {
          acceptPage(this.records, data)
          return
        }
        if (!acceptPage(this.primary, data)) {
          if (this.primary.failed) this.pageLoadFailed()
          return
        }
        if (this.selectingAll) this.setAllSelected(true)
        if (this.playWhenLoaded) this.playAll()
        break
      case 'written':
        if (['like', 'unlike'].includes(data.kind)) {
          const favorite = data.kind === 'like'
          this.primary.items = this.remote.map((t) => (t.id === data.id ? { ...t, favorite } : t))
          for (const key of ['cached', 'history', 'queue']) {
            if (this.state[key].some((t) => t.id === data.id))
              this.state[key] = this.state[key].map((t) => (t.id === data.id ? { ...t, favorite } : t))
          }
          if (this.active?.id === data.id) this.state.current = { ...this.state.current, favorite }
          if (this.view === 'likes') this.refresh()
        } else {
          if (data.kind === 'add') this.resetSelection()
          if (data.kind === 'delete') {
            const keep = (entry) => entry.type !== 'playlist' || entry.list?.guid !== data.guid
            this.past = this.past.filter(keep)
            this.future = this.future.filter(keep)
            if (this.activeList?.guid === data.guid && this.kind === 'playlist')
              this.go('songs', null, 'library', false)
          }
          if (data.kind === 'rename' && this.activeList?.guid === data.guid)
            this.activeList = { ...this.activeList, name: data.name }
          this.requestPlaylists()
          if (this.kind === 'playlist' && this.activeList?.guid === data.guid) this.refresh()
        }
    }
  }
}
