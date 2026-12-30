import { useLayoutEffect, useRef } from 'react'
import { observer } from 'mobx-react-lite'
import { tr } from './i18n.mjs'

export default observer(function NavRail({ children, settings }) {
  const rail = useRef(null),
    links = useRef(null),
    lens = useRef(null)
  const preview = useRef(null)

  // The settings button is fixed, while the playlists above it can scroll.
  function place(snap = false) {
    const host = rail.current,
      list = links.current,
      glass = lens.current
    if (!host) return
    if (!host.contains(preview.current)) preview.current = null
    const target = preview.current || host.querySelector('[aria-current="page"]')
    const inList = list.contains(target)
    const y = target ? target.offsetTop - (inList ? list.scrollTop : 0) : 0
    const visible = target && (!inList || (y >= 0 && y + target.offsetHeight <= list.clientHeight))
    glass.classList.toggle('snap', snap || !glass.classList.contains('visible'))
    glass.classList.toggle('visible', !!visible)
    glass.classList.toggle('preview', !!preview.current && !preview.current.hasAttribute('aria-current'))
    if (visible) glass.style.setProperty('--target-y', y)
  }
  function follow(event) {
    if (event.pointerType === 'touch') return
    const target = event.target.closest('nav > button, .setting')
    if (preview.current === target) return
    if (
      !target &&
      links.current.contains(event.target) &&
      event.clientY < links.current.lastElementChild.getBoundingClientRect().bottom
    )
      return
    preview.current = target
    place()
  }
  function restore() {
    preview.current = null
    place()
  }
  function syncScroll() {
    preview.current = rail.current.querySelector('nav > button:hover, .setting:hover')
    place(true)
  }
  useLayoutEffect(() => {
    place()
  })
  useLayoutEffect(() => {
    const resize = new ResizeObserver(() => place(true))
    resize.observe(links.current)
    return () => resize.disconnect()
  }, [])
  return (
    <div
      ref={rail}
      className="nav-rail"
      onPointerOver={follow}
      onPointerLeave={restore}
      onPointerCancel={restore}
    >
      <div ref={lens} className="nav-lens" aria-hidden="true" />
      <nav ref={links} aria-label={tr('主导航')} onScroll={syncScroll}>
        {children}
      </nav>
      {settings}
    </div>
  )
})
