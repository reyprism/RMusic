import test from 'node:test'
import assert from 'node:assert/strict'
import { autorun } from 'mobx'
import { PlayerStore } from './player.mjs'

const song = (n) => ({
  id: 'track-' + n,
  title: 'Track ' + n,
  artist: 'Artist',
  album: 'Album',
  path: n + '.flac',
})
const remote = (n) => ({ ...song(n), path: '', scope: 'test', guid: 'guid-' + n })
const server = { scope: 'test', kind: 'navidrome', address: 'https://example.invalid', username: 'tester' }

// Give each test an isolated WebView bridge and page history. No real user data.
function fixture(t, initial = {}) {
  const saved = new Map()
  const messages = []
  const host = new EventTarget()
  host.ipc = { postMessage: (value) => messages.push(JSON.parse(value)) }
  host.localStorage = {
    getItem: (key) => saved.get(key) ?? null,
    setItem: (key, value) => saved.set(key, value),
  }
  const player = new PlayerStore(host)
  const unmount = player.mount()
  t.after(unmount)
  const settings = { ...player.settings, scope: 'test', servers: [server], language: 'zh-CN' }
  host.receive('sync', { settings, ...initial })
  return { player, host, messages, saved, unmount }
}

test('catalog counts local groups and combines local songs with paginated server totals', (t) => {
  const { player, host } = fixture(t, { library: [song(1), song(2)] })
  player.go('albums')
  assert.equal(player.listCount, 1)
  player.go('artists')
  assert.equal(player.listCount, 1)
  host.receive('patch', { connected: true })
  player.go('songs')
  host.receive('remote', {
    kind: 'library',
    page: 1,
    serial: player.primary.serial,
    items: [remote(3)],
    total: 2,
  })
  assert.equal(player.listCount, '3+')
  player.loadPage()
  host.receive('remote', {
    kind: 'library',
    page: 2,
    serial: player.primary.serial,
    items: [remote(4)],
    total: 2,
  })
  assert.equal(player.listCount, 4)
  player.setFilter('Track 3')
  assert.equal(player.listCount, 1)
})

test('clock ticks update lyrics without invalidating visible rows or rewriting the queue', (t) => {
  const current = song(1)
  const { player, host, messages } = fixture(t, {
    library: [current],
    current,
    queue: [current],
    lyrics: [
      [0, 'one'],
      [5000, 'two'],
    ],
  })
  let renders = 0
  const stop = autorun(() => {
    void player.shown
    renders++
  })
  t.after(stop)
  for (let i = 0; i < 120; i++)
    host.receive('time', { ms: i * 100, lyricIndex: i < 50 ? 0 : 1, lyricProgress: i })
  assert.equal(renders, 1)
  assert.equal(player.homeLyrics.find((line) => line.offset === 0).text, 'two')
  player.go('songs')
  player.details()
  assert.deepEqual(
    messages.filter((m) => m.cmd === 'lyricsVisible').map((m) => m.value),
    [true, false, true],
  )
  assert.equal(
    messages.some((m) => m.cmd === 'queue'),
    false,
  )
})

test('page history retains navigation arguments and excludes track paths and dialogs', (t) => {
  const { player, saved } = fixture(t, { library: [song(1)] })
  player.go('songs')
  player.setFilter('Track')
  player.openGroup({ type: 'album', name: 'Album', scope: '', track: song(1) })
  player.login(server)
  const stored = saved.get('rmusic.lastPage.test')
  assert.equal(JSON.parse(stored).page, 'related')
  assert.ok(!stored.includes('flac') && !stored.includes('login'))
  player.back()
  assert.equal(player.filter, 'Track')
  player.back(true)
  assert.equal(player.profile.name, 'Album')
  assert.equal(player.rows.length, 1)
})

test('remote favorites patch visible tracks and the active queue without mutating the input', (t) => {
  const track = remote(2)
  const { player, host } = fixture(t, {
    connected: true,
    current: track,
    queue: [track],
    history: [track],
    cached: [track],
  })
  player.go('songs')
  host.receive('remote', {
    kind: 'library',
    page: 1,
    serial: player.primary.serial,
    items: [track],
    total: 1,
  })
  host.receive('written', { kind: 'like', id: track.id })
  for (const item of [
    player.rows[0],
    player.active,
    player.state.queue[0],
    player.state.history[0],
    player.state.cached[0],
  ])
    assert.equal(item.favorite, true)
  assert.equal(track.favorite, undefined)
})

test('old requests cannot replace the new view or apply a selection to another server', (t) => {
  const { player, host } = fixture(t, { connected: true })
  player.go('songs')
  const serial = player.primary.serial
  player.go('likes')
  host.receive('remote', { kind: 'library', page: 1, serial, items: [remote(1)], total: 1 })
  assert.equal(player.rows.length, 0)
  host.receive('remote', {
    kind: 'favorites',
    page: 1,
    serial: player.primary.serial,
    items: [remote(2)],
    total: 1,
  })
  player.setSelecting(true)
  player.toggleSelectAll()
  assert.equal(player.selection.size, 1)
  host.receive('settings', { ...player.settings, scope: 'another' })
  assert.equal(player.selecting, false)
  assert.equal(player.selection.size, 0)
  assert.equal(player.remote.length, 0)
})

test('unmount removes native callbacks and keyboard handlers', (t) => {
  const { host, messages, unmount } = fixture(t)
  const event = Object.assign(new Event('keydown'), { code: 'Space', key: ' ' })
  host.dispatchEvent(event)
  unmount()
  host.dispatchEvent(event)
  assert.equal(host.receive, undefined)
  assert.equal(messages.filter((m) => m.cmd === 'toggle').length, 1)
})
