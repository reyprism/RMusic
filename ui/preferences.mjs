const pages = [
  'home',
  'songs',
  'albums',
  'artists',
  'likes',
  'recent',
  'settings',
  'cache',
  'search',
  'nas',
  'related',
]
const text = (value) => (typeof value === 'string' ? value : '')

// Save only navigation arguments. Never persist a whole track, a local path,
// transient dialog state or any of the account's server responses here.
export function desktopPage(state, scope = '') {
  if (!pages.includes(state?.page)) return null
  const page = state.page
  const result = {
    page,
    list: null,
    type: 'library',
    text: '',
    filter: text(state.filter),
    sort: ['title', 'album', 'artist', 'duration'].includes(state.sort) ? state.sort : '',
    direction: state.direction === -1 ? -1 : 1,
    albumTab: false,
    drawer: state.drawer === true,
    queueOpen: state.queueOpen === true,
  }
  if (page === 'search') {
    result.text = text(state.text).trim().slice(0, 120)
    if (!result.text) return null
  }
  if (page === 'nas' || page === 'related') {
    const item = state.list
    const guid = text(item?.guid)
    const name = text(item?.name)
    if (!name.trim() || (item.scope && item.scope !== scope)) return null
    if (page === 'nas') {
      if (!scope || !guid) return null
      result.list = { guid, name, scope }
      result.type = 'playlist'
    } else {
      if (!['artist', 'album'].includes(item.type)) return null
      result.list = {
        guid,
        name,
        scope: text(item.scope),
        type: item.type,
        albumArtist: text(item.albumArtist),
      }
      result.type = guid ? item.type : 'search'
      result.albumTab = item.type === 'artist' && state.albumTab === true
    }
  }
  return result
}

export const shortcutLabels = {
  toggle: '播放 / 暂停',
  prev: '上一首',
  next: '下一首',
  window: '显示 / 隐藏主窗口',
}
const displayKeys = { ArrowLeft: '←', ArrowRight: '→', ArrowUp: '↑', ArrowDown: '↓', Space: '空格' }
export function shortcutText(chord, translate = (text) => text) {
  return chord
    ?.split('+')
    .map((key) => translate(displayKeys[key] || key))
    .join(' + ')
}

export function shortcutFromEvent(event) {
  const { code, ctrlKey, altKey, shiftKey, metaKey } = event
  if (metaKey || !code) return ''
  const key = code.replace(/^(Key|Digit)/, '')
  const fn = /^F([1-9]|1[013-9]|2[0-4])$/.test(key)
  if (
    !fn &&
    (!(ctrlKey || altKey) ||
      !/^([A-Z0-9]|Space|Arrow(Left|Right|Up|Down)|Home|End|PageUp|PageDown|Delete|Insert)$/.test(key))
  )
    return ''
  return [ctrlKey && 'Ctrl', altKey && 'Alt', shiftKey && 'Shift', key].filter(Boolean).join('+')
}
