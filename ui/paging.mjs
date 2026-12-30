// A failed request never advances the committed page. Each list owns its own
// cursor so late song responses cannot change the artist's album tab.
export function newList() {
  return { items: [], page: 0, total: 0, received: 0, pending: 0, failed: 0, serial: 0, error: '' }
}

export function startPage(list, page, serial) {
  if (list.pending || (page !== 1 && page !== list.page + 1)) return false
  Object.assign(list, { pending: page, serial, failed: 0, error: '' })
  return true
}

export function failPage(list, serial, message = '') {
  if (!list.pending || serial !== list.serial) return false
  list.failed = list.pending
  list.error = message
  list.pending = 0
  return true
}

export function acceptPage(list, data) {
  if (!list.pending || data.serial !== list.serial || data.page !== list.pending) return false
  const previous = data.page === 1 ? [] : list.items
  const items = data.items
  // The native bridge discards invalid tracks. Count raw server rows for pagination.
  const received = data.received ?? items?.length
  const offset = data.page === 1 ? 0 : list.received
  if (!Array.isArray(items) || (!received && data.total > offset)) {
    failPage(list, data.serial)
    return false
  }
  list.items = previous.concat(items)
  list.received = offset + received
  list.total = data.total
  list.page = data.page
  list.pending = 0
  return true
}

export function hasNextPage(list) {
  return list.page > 0 && list.received < list.total
}
