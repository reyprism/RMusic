import test from 'node:test'
import { readdirSync, readFileSync } from 'node:fs'
import { english, locale, quantity, setLanguage, tr } from './i18n.mjs'
import assert from 'node:assert/strict'
import { defaultColor, fromHsv, normalizeHex, presets, themeStyle, toHsv } from './theme.mjs'
import { newList, startPage, acceptPage, failPage, hasNextPage } from './paging.mjs'
import { desktopPage, shortcutFromEvent, shortcutText } from './preferences.mjs'
import {
  bytes,
  clock,
  credits,
  maxMib,
  filterGroups,
  filterTracks,
  groupTracks,
  lyricWindow,
  relatedTracks,
  sourceTracks,
  unique,
  sortTracks,
  recentSearches,
} from './music.mjs'

test('home lyrics follow the same index, translations and seek timestamps as the player', () => {
  const lines = [
    [100, '前奏后'],
    [600, '测试行\n译文'],
    [900, '结尾'],
  ]
  assert.deepEqual(lyricWindow([], null), [])
  assert.deepEqual(
    lyricWindow(lines, null).map((line) => line.offset),
    [0, 1],
  )
  const middle = lyricWindow(lines, 1)
  assert.deepEqual(
    middle.map((line) => line.offset),
    [-1, 0, 1],
  )
  assert.deepEqual(middle[1].parts, ['测试行', '译文'])
  assert.equal(middle[1].ms, 600)
  assert.deepEqual(
    lyricWindow(lines, 2).map((line) => line.offset),
    [-1, 0],
  )
})

test('desktop navigation is account-bound and excludes track payloads and dialogs', () => {
  const artist = desktopPage(
    {
      page: 'related',
      list: { name: '歌手', guid: 'artist1', type: 'artist', scope: 'nas', track: { path: 'private' } },
      albumTab: true,
      filter: '现场',
      dialog: 'deleteTrack',
      sort: 'title',
      direction: -1,
    },
    'nas',
  )
  assert.equal(artist.type, 'artist')
  assert.equal(artist.filter, '现场')
  assert.equal(artist.albumTab, true)
  assert.equal(artist.list.track, undefined)
  assert.equal(artist.dialog, undefined)
  assert.deepEqual(desktopPage(JSON.parse(JSON.stringify(artist)), 'nas'), artist)
  assert.equal(desktopPage(artist, 'other'), null)
  const set = desktopPage({ page: 'nas', list: { guid: 'set', name: '歌单' } }, 'account')
  assert.equal(set.type, 'playlist')
  assert.equal(desktopPage(set, 'other'), null)
  const local = desktopPage({ page: 'related', list: { name: '专辑', albumArtist: '组合', type: 'album' } })
  assert.equal(local.list.albumArtist, '组合')
  assert.equal(local.type, 'search')
  assert.equal(desktopPage({ page: 'search', text: '  试听 ' }).text, '试听')
  for (const value of [
    null,
    {},
    { page: 'unknown' },
    { page: 'related' },
    { page: 'search' },
    { page: 'nas', list: {} },
  ]) {
    assert.equal(desktopPage(value), null)
  }
})

test('shortcut recording uses stable key codes and localized labels', () => {
  const mods = { ctrlKey: true, altKey: true }
  for (const [code, label] of [
    ['Space', '空格'],
    ['ArrowLeft', '←'],
    ['ArrowRight', '→'],
    ['KeyM', 'M'],
  ]) {
    assert.equal(shortcutText(shortcutFromEvent({ ...mods, code })), 'Ctrl + Alt + ' + label)
  }
  assert.equal(shortcutFromEvent({ code: 'Digit4', ctrlKey: true, shiftKey: true }), 'Ctrl+Shift+4')
  assert.equal(shortcutFromEvent({ code: 'F8' }), 'F8')
  assert.equal(shortcutFromEvent({ code: 'F11' }), 'F11')
  for (const code of ['KeyM', 'F12', 'Space', 'ControlLeft', 'Enter', 'Tab', 'Escape', 'F25']) {
    assert.equal(shortcutFromEvent({ code }), '')
  }
  assert.equal(shortcutFromEvent({ code: 'KeyK', metaKey: true, ...mods }), '')
})

test('theme color round trips, hue endpoints and grayscale editing', () => {
  assert.equal(defaultColor, '#8A68ED')
  for (const hex of [...presets.map(([, hex]) => hex), '#010000', '#FFFFFF', '#000000', '#888888']) {
    assert.equal(fromHsv(toHsv(hex)), hex)
  }
  assert.equal(toHsv('#888888', 238).h, 238)
  assert.equal(fromHsv({ h: 360, s: 1, v: 1 }), '#FF0000')
  assert.equal(normalizeHex(' 08b6ab '), '#08B6AB')
  for (const input of ['#12', '#12abgg', 'url(a)', 'foo#123456', '#00889900', null]) {
    assert.equal(normalizeHex(input), null)
  }
})

test('theme foreground hues match the mini player on light and dark surfaces', () => {
  assert.equal(themeStyle('#08B6AB')['--tone-dark'], '#6CD4CD')
  assert.equal(themeStyle('#FFFFFF')['--tone-light'], '#565656')
  assert.equal(themeStyle('#000000')['--tone-dark'], '#B4B4B4')
})
test('album order, numeric sorting, and restoring the original list', () => {
  const tracks = [
    { title: 'A10', duration: 1 },
    { title: 'A2', trackNumber: 2, duration: 50 },
    { title: 'A', trackNumber: 1, duration: 70 },
  ]
  assert.deepEqual(sortTracks(tracks, 'trackNumber'), [tracks[2], tracks[1], tracks[0]])
  assert.deepEqual(
    sortTracks(tracks, 'title').map((t) => t.title),
    ['A', 'A2', 'A10'],
  )
  assert.deepEqual(
    sortTracks(tracks, 'duration', -1).map((t) => t.duration),
    [70, 50, 1],
  )
  assert.equal(sortTracks(tracks, ''), tracks)
  assert.equal(tracks[0].title, 'A10')
})
test('recent searches are bounded and deduplicated', () => {
  assert.deepEqual(recentSearches(['Hi', 'hey'], ' hi '), ['hi', 'hey'])
  assert.equal(
    recentSearches(
      Array.from({ length: 8 }, (_, i) => String(i)),
      '9',
    ).length,
    8,
  )
})
test('custom quota, including off and over limit', () => {
  assert.equal(maxMib('5'), 5120)
  assert.equal(maxMib('.5'), 512)
  assert.equal(maxMib(0), 0)
  for (const s of ['', 'nan', Infinity, 1024.1, -5, 0.00001, null]) assert.equal(maxMib(s), null)
})
test('first load and next page retry exactly once, preserving committed songs', () => {
  const list = newList()
  assert.ok(startPage(list, 1, 1))
  assert.ok(failPage(list, 1, 'timeout'))
  assert.equal(list.failed, 1)
  assert.equal(list.page, 0)
  assert.ok(startPage(list, list.failed, 2))
  assert.equal(list.error, '')
  assert.ok(acceptPage(list, { serial: 2, page: 1, items: ['a'], total: 2 }))
  assert.ok(hasNextPage(list))
  assert.ok(startPage(list, 2, 3))
  assert.equal(startPage(list, 2, 4), false)
  assert.ok(failPage(list, 3))
  assert.deepEqual(list.items, ['a'])
  assert.equal(list.page, 1)
  assert.equal(startPage(list, 3, 5), false)
  assert.ok(startPage(list, list.failed, 6))
  assert.ok(acceptPage(list, { serial: 6, page: 2, items: ['b'], total: 2 }))
  assert.equal(acceptPage(list, { serial: 6, page: 2, items: ['b'], total: 2 }), false)
  assert.deepEqual(list.items, ['a', 'b'])
  assert.equal(hasNextPage(list), false)
})
test('artist songs and albums ignore stale responses and keep independent errors', () => {
  const songs = newList(),
    albums = newList()
  startPage(songs, 1, 10)
  startPage(albums, 1, 11)
  assert.equal(failPage(songs, 11), false)
  assert.equal(acceptPage(albums, { serial: 10, page: 1, items: ['x'], total: 1 }), false)
  assert.equal(acceptPage(albums, { serial: 11, page: 1, items: [], total: 2 }), false)
  assert.equal(albums.failed, 1)
  assert.ok(acceptPage(songs, { serial: 10, page: 1, items: ['song'], received: 2, total: 2 }))
  assert.equal(hasNextPage(songs), false)
  Object.assign(albums, newList())
  startPage(albums, 1, 12)
  assert.equal(acceptPage(albums, { serial: 11, page: 1, items: ['stale'], total: 1 }), false)
  assert.ok(acceptPage(albums, { serial: 12, page: 1, items: [], total: 0 }))
  assert.equal(albums.failed, 0)
})
test('storage and playback values', () => {
  assert.equal(bytes(0), '0 B')
  assert.equal(bytes(1024 ** 3 * 5), '5 GB')
  assert.equal(clock(3735000), '62:15')
})
test('local search by track, album and artist', () => {
  const t = { id: 'test-a', title: 'Coast', album: 'Waters', artist: '林屿' }
  assert.deepEqual(filterTracks([t], 'coAs 林'), [t])
  assert.deepEqual(filterTracks([t], 'moon'), [])
  assert.equal(unique([t, t]).length, 1)
})
test('artist links preserve groups and select a single collaborator', () => {
  const a = { name: 'AC/DC', guid: '1' }
  const b = { name: '小林', guid: '2' }
  const duet = { artists: [a, b] }
  const namesake = { artists: [{ ...b, guid: '3' }] }
  const old = { artist: 'AC/DC / 小林' }
  assert.deepEqual(credits(duet, 'artist'), [a, b])
  assert.deepEqual(
    credits(old, 'artist').map((c) => c.name),
    ['AC/DC', '小林'],
  )
  assert.deepEqual(credits({ artist: '未知歌手' }, 'artist'), [])
  const tracks = [duet, namesake, old, { artist: '小林乐队', title: '小林' }]
  assert.deepEqual(relatedTracks(tracks, { type: 'artist', ...b }), [duet, old])
})
test('album links distinguish IDs and local album artists, with an old-cache fallback', () => {
  const a = { album: 'Stories', albumGuid: '1' }
  const b = { album: 'Stories', albumGuid: '2' }
  const old = { album: ' stories ' }
  const local = { album: 'Stories', albumArtist: '木', artist: '木 / 水' }
  const other = { album: 'Stories', albumArtist: '水' }
  const item = (track) => ({ type: 'album', ...credits(track, 'album')[0] })
  assert.deepEqual(relatedTracks([a, b, old], item(a)), [a, old])
  assert.deepEqual(relatedTracks([local, other, { title: 'Stories' }], item(local)), [local])
  assert.deepEqual(credits({}, 'album'), [])
})
test('library sources keep local and cached albums separate', () => {
  const a = { id: 'local', path: 'a.flac', artist: '木', album: '向阳' }
  const b = { id: 'nas', scope: 'demo', artist: '木', album: '向阳', albumGuid: 'ab' }
  const tracks = [a, b]
  assert.deepEqual(sourceTracks(tracks, 'local'), [a])
  assert.deepEqual(sourceTracks(tracks, 'nas'), [b])
  assert.deepEqual(sourceTracks(tracks, 'all'), tracks)
  const albums = groupTracks(tracks, 'album')
  assert.equal(albums.length, 2)
  assert.equal(albums.find((t) => t.scope === 'demo').coverKey, 'nas')
  assert.deepEqual(
    relatedTracks(
      tracks,
      albums.find((t) => t.scope === 'demo'),
    ),
    [b],
  )
  assert.equal(groupTracks(tracks, 'artist').length, 2)
})
test('a local album artist can open the credited tracks even with missing artist tags', () => {
  const tracks = [
    { id: 'a', album: '冬', artist: '未知歌手', albumArtist: '白鹭' },
    { id: 'b', album: '冬', artist: '白鹭 / 青山', albumArtist: '白鹭' },
  ]
  const group = groupTracks(tracks, 'artist').find((item) => item.name === '白鹭')
  assert.equal(group.count, 2)
  assert.equal(group.albumCount, 1)
  assert.deepEqual(relatedTracks(tracks, group), tracks)
})
test('local groups count distinct albums and support clickable individual credits', () => {
  const tracks = [
    { id: 'a', artist: '风 / 叶', album: '海' },
    { id: 'b', artist: '风', album: '海' },
    { id: 'c', artist: '风', album: '山' },
    { id: 'd', artist: '风', album: '' },
  ]
  const artists = groupTracks(tracks, 'artist')
  const wind = artists.find((item) => item.name === '风')
  assert.equal(wind.count, 4)
  assert.equal(wind.albumCount, 2)
  const albums = groupTracks(relatedTracks(tracks, wind), 'album')
  assert.equal(albums.length, 2)
  assert.equal(filterGroups(albums, '叶')[0].count, 2)
  assert.equal(filterGroups(artists, '叶')[0].albumCount, 1)
  assert.equal(
    relatedTracks(
      tracks,
      albums.find((t) => t.name === '海'),
    ).length,
    2,
  )
})

test('manual language wins over Windows and System follows its display language', () => {
  const previous = locale.value
  try {
    setLanguage({ language: 'system', resolvedLanguage: 'zh-CN' })
    assert.equal(tr('设置'), '设置')
    setLanguage({ language: 'en', resolvedLanguage: 'zh-CN' })
    assert.equal(tr('设置'), 'Settings')
    assert.equal(quantity(1), '1 song')
    assert.equal(quantity(2, 'artists'), '2 artists')
    assert.equal(shortcutText('Ctrl+Alt+Space', tr), 'Ctrl + Alt + Space')
    assert.equal(tr('新版本 {version} 可用', { version: 'v0.2.0' }), 'v0.2.0 is available')
    setLanguage({ language: 'zh-CN', resolvedLanguage: 'en' })
    assert.equal(quantity(2, 'albums'), '2 张专辑')
    setLanguage({ language: 'system', resolvedLanguage: 'en' })
    assert.equal(tr('音乐服务器'), 'Music servers')
  } finally {
    locale.value = previous
  }
})

test('all translated controls have English text and matching interpolation fields', () => {
  const fields = (s) => (s.match(/\{\w+\}/g) || []).sort()
  for (const [key, value] of Object.entries(english)) {
    assert.deepEqual(fields(value), fields(key), key)
    assert.ok(value.trim() && !/\p{Script=Han}/u.test(value), key)
  }
  const components = readdirSync(new URL('.', import.meta.url)).filter((file) => file.endsWith('.jsx'))
  for (const file of [...components, 'player.mjs', 'preferences.mjs', 'theme.mjs']) {
    const code = readFileSync(new URL(file, import.meta.url), 'utf8')
    for (const [, key] of code.matchAll(/'([^'\n]*\p{Script=Han}[^'\n]*)'/gu)) {
      assert.ok(Object.hasOwn(english, key), file + ' missing ' + key)
    }
  }
})
