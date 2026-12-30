import { locale } from './i18n.mjs'
export function clock(ms = 0) {
  const s = Math.max(0, Math.floor(ms / 1000))
  return Math.floor(s / 60) + ':' + String(s % 60).padStart(2, '0')
}
// Keep the current line centered even during the intro and at the end of the track.
export function lyricWindow(lines, index) {
  if (!lines.length) return []
  const center = Math.min(index ?? 0, lines.length - 1)
  const start = Math.max(0, center - 1)
  return lines.slice(start, center + 2).map(([ms, text], i) => ({
    ms,
    text,
    parts: text.split('\n'),
    offset: start + i - center,
  }))
}
export function bytes(n = 0) {
  if (n < 1024) return n + ' B'
  const i = Math.min(Math.floor(Math.log2(n) / 10), 4)
  return Number((n / 1024 ** i).toFixed(i < 3 ? 1 : 2)) + ' ' + ['B', 'KB', 'MB', 'GB', 'TB'][i]
}
export function filterTracks(tracks, needle) {
  const parts = needle.trim().toLowerCase().split(/\s+/)
  if (!parts[0]) return tracks
  return tracks.filter((t) => {
    const all = [t.title, t.artist, t.album].join(' ').toLowerCase()
    return parts.every((part) => all.includes(part))
  })
}
// Older cache entries and local Windows tags only contain display strings.
// Prefer structured credits so a name containing a slash stays intact.
export function credits(track, type) {
  if (type === 'album') {
    const name = track.album?.trim()
    return name ? [{ name, guid: track.albumGuid, albumArtist: track.albumArtist }] : []
  }
  if (track.artists?.length) return track.artists
  return (track.artist || '')
    .split(/\s+\/\s+|[;；、]/)
    .map((name) => ({ name: name.trim() }))
    .filter(({ name }) => name && name !== '未知歌手')
}

const normalized = (value) => value?.trim().toLowerCase()
const collators = {
  'zh-CN': new Intl.Collator('zh-Hans-CN', { numeric: true }),
  en: new Intl.Collator('en', { numeric: true }),
}
export function sortTracks(tracks, field, direction = 1) {
  if (!field) return tracks
  return [...tracks].sort((a, b) => {
    if (field === 'trackNumber') {
      return (a.trackNumber || Infinity) - (b.trackNumber || Infinity)
    }
    if (field === 'duration') return ((a.duration || 0) - (b.duration || 0)) * direction
    return collators[locale.value].compare(a[field] || '', b[field] || '') * direction
  })
}
export function recentSearches(terms, query) {
  const cleaned = query.trim()
  if (!cleaned) return terms
  return [cleaned, ...terms.filter((item) => normalized(item) !== normalized(cleaned))].slice(0, 8)
}
function indexedArtists(track) {
  const performers = credits(track, 'artist')
  if (!track.albumArtist || track.albumArtist === track.artist) return performers
  return [...performers, ...credits({ artist: track.albumArtist }, 'artist')]
}
export function relatedTracks(tracks, item) {
  return tracks.filter((track) => {
    if (item.scope != null && item.scope !== (track.scope || '')) return false
    const parts = item.type === 'artist' ? indexedArtists(track) : credits(track, 'album')
    return parts.some((credit) => {
      if (item.guid && credit.guid) return item.guid === credit.guid
      if (normalized(credit.name) !== normalized(item.name)) return false
      return (
        !item.albumArtist ||
        !credit.albumArtist ||
        normalized(item.albumArtist) === normalized(credit.albumArtist)
      )
    })
  })
}
export function sourceTracks(tracks, source) {
  if (source === 'local') return tracks.filter((t) => t.path)
  if (source === 'nas') return tracks.filter((t) => !t.path)
  return tracks
}

// Local files and offline NAS entries use the same shape as the paged NAS
// lists. Group by album artist so collaborations stay on their original album.
export function groupTracks(tracks, type) {
  const groups = new Map()
  for (const t of tracks) {
    const scope = t.scope || ''
    const album = t.album?.trim()
    const albumKey = album && (t.albumGuid || JSON.stringify([normalized(album), normalized(t.albumArtist)]))
    const parts = type === 'artist' ? indexedArtists(t) : credits(t, 'album')
    const seen = new Set()
    for (const part of parts) {
      const key = JSON.stringify([scope, type === 'album' ? albumKey : part.guid || normalized(part.name)])
      if (seen.has(key)) continue
      seen.add(key)
      if (!groups.has(key)) {
        groups.set(key, {
          ...part,
          type,
          key,
          scope,
          count: 0,
          coverKey: t.id,
          albums: new Set(),
          people: new Map(),
        })
      }
      const item = groups.get(key)
      item.count++
      if (type === 'artist') {
        if (albumKey) item.albums.add(albumKey)
      } else {
        const names = credits(t.albumArtist ? { artist: t.albumArtist } : t, 'artist')
        for (const a of names) item.people.set(a.guid || normalized(a.name), a)
      }
    }
  }
  return Array.from(groups.values(), ({ albums, people, ...item }) => ({
    ...item,
    albumCount: albums.size,
    artists: [...people.values()],
  })).sort((a, b) => collators[locale.value].compare(a.name, b.name))
}

export function filterGroups(items, term) {
  const q = normalized(term)
  if (!q) return items
  return items.filter((g) =>
    [g.name, ...credits(g, 'artist').map((a) => a.name)].some((v) => normalized(v)?.includes(q)),
  )
}
export function maxMib(gb) {
  if (gb === '' || gb === null || !Number.isFinite(+gb) || +gb < 0 || +gb > 1024) return null
  if (+gb > 0 && +gb < 1 / 1024) return null
  return Math.round(+gb * 1024)
}
export function unique(list) {
  return Array.from(new Map(list.map((t) => [t.id, t])).values())
}
