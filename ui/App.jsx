import { useLayoutEffect, useRef } from 'react'
import { observer } from 'mobx-react-lite'
import { runInAction } from 'mobx'
import { defaultColor } from './theme.mjs'
import { usePlayer, usePresence } from './shared.jsx'
import { Sidebar, Header } from './Navigation.jsx'
import { Home } from './Home.jsx'
import { Library } from './Library.jsx'
import { Settings, Cache } from './Settings.jsx'
import { Tracks } from './Tracks.jsx'
import { PlayerBar } from './PlayerBar.jsx'
import { TrackMenu } from './TrackMenu.jsx'
import { Dialogs } from './Dialogs.jsx'
import LyricsDrawer from './LyricsDrawer.jsx'
import QueueDrawer from './QueueDrawer.jsx'

const Pages = observer(function Pages() {
  const player = usePlayer()
  const main = useRef(null)
  const { view, scrollRevision } = player
  useLayoutEffect(() => {
    main.current.scrollTop = 0
  }, [scrollRevision])
  const Page = { home: Home, settings: Settings, cache: Cache }[view] || Library
  return (
    <main ref={main} inert={player.blocked} onScroll={player.closeMenu}>
      <Page />
      {view !== 'settings' && <Tracks />}
    </main>
  )
})

const Notice = observer(function Notice() {
  const player = usePlayer()
  const [message, ref] = usePresence(player.message, 'toast')
  return message ? (
    <div ref={ref} className="notice" role="status">
      {message}
    </div>
  ) : null
})

export default observer(function App() {
  const player = usePlayer()
  useLayoutEffect(() => player.mount(), [player])
  const { focusTarget } = player
  useLayoutEffect(() => {
    if (!focusTarget) return
    // Apply focus after React clears inert and commits the new page.
    const target = document.querySelector(focusTarget)
    if (focusTarget === '#servers') target?.scrollIntoView({ block: 'center' })
    else target?.focus({ preventScroll: true })
    runInAction(() => {
      player.focusTarget = ''
    })
  }, [player, focusTarget])
  const style = { ...player.palette }
  if (player.state.picture) style['--artwork'] = 'url(' + player.state.picture + ')'
  return (
    <div
      className={['shell', player.miniNav && 'compact', player.themeColor !== defaultColor && 'tinted']
        .filter(Boolean)
        .join(' ')}
      style={style}
    >
      <Sidebar />
      <Header />
      <Pages />
      {player.active && <LyricsDrawer />}
      <QueueDrawer />
      <PlayerBar />
      <TrackMenu />
      <Dialogs />
      <Notice />
    </div>
  )
})
