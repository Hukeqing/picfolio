import { useLayoutEffect, useRef, useState, type MouseEvent as ReactMouseEvent } from 'react'
import type { ItemSummary } from '../types'
import { isDiffCoverItem } from '../utils'

type Props = {
  items: ItemSummary[]
  currentItemId: number
  onNavigate: (path: string, options?: { replace?: boolean }) => void
  onContextMenu: (event: ReactMouseEvent, item: ItemSummary) => void
}

const PictureDiffRail = ({ items, currentItemId, onNavigate, onContextMenu }: Props) => {
  const list = useRef<HTMLDivElement>(null)
  const [collapsed, setCollapsed] = useState(false)
  const current = items.findIndex(item => item.id === currentItemId)

  useLayoutEffect(() => {
    const node = list.current
    if (!node) return
    const reveal = () => {
      const active = node.querySelector<HTMLElement>('[aria-current]')
      if (!active) return
      const left = active.offsetLeft - 5
      const right = left + active.offsetWidth + 10
      if (left < node.scrollLeft || right > node.scrollLeft + node.clientWidth) {
        node.scrollLeft = (left + right - node.clientWidth) / 2
      }
    }
    reveal()
    const observer = new ResizeObserver(reveal)
    observer.observe(node)
    return () => observer.disconnect()
  }, [current, currentItemId, items.length, collapsed])

  useLayoutEffect(() => {
    const node = list.current
    if (!node) return
    const scroll = (event: WheelEvent) => {
      if (event.ctrlKey || event.shiftKey || Math.abs(event.deltaX) >= Math.abs(event.deltaY)) return
      const before = node.scrollLeft
      const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? node.clientWidth : 1
      node.scrollLeft += event.deltaY * unit
      if (before !== node.scrollLeft) event.preventDefault()
    }
    node.addEventListener('wheel', scroll, { passive: false })
    return () => node.removeEventListener('wheel', scroll)
  }, [])

  return (
    <aside className="home__diff-rail" aria-label="同组差分图">
      <button type="button" className="home__diff-rail-toggle" aria-expanded={!collapsed}
        title={collapsed ? '展开差分缩略图' : '收起差分缩略图'}
        onClick={() => setCollapsed(value => !value)}>
        <span>差分</span>
        <strong aria-live="polite">{current + 1} / {items.length}</strong>
        <svg width="14" height="14" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path d="m3 6 5 5 5-5" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>
      <div className="home__diff-rail-list" hidden={collapsed} ref={list} role="group"
        aria-label="选择同组差分图，向左或向上查看上一张，向右或向下查看下一张"
        onKeyDown={event => {
          if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return
          const index = items.findIndex(item => String(item.id) === (event.target as HTMLElement).dataset.id)
          if (index < 0) return
          const target = ({
            ArrowLeft: index - 1,
            ArrowUp: index - 1,
            ArrowRight: index + 1,
            ArrowDown: index + 1,
            Home: 0,
            End: items.length - 1
          } as Record<string, number>)[event.key]
          if (target === undefined) return
          event.preventDefault()
          const button = list.current?.children[target] as HTMLButtonElement | undefined
          button?.focus({ preventScroll: true })
          button?.click()
        }}>
        {items.map((item, index) => {
          const active = index === current
          const cover = isDiffCoverItem(item)
          return (
            <button key={item.id} data-id={item.id} type="button"
              className="home__diff-rail-item"
              tabIndex={active ? 0 : -1}
              aria-current={active || undefined}
              title={`${item.name} · #${item.id} · ← ↑ 上一张 · → ↓ 下一张`}
              aria-label={`第 ${index + 1} 张，${cover ? '首图，' : ''}${item.name}，编号 ${item.id}`}
              onClick={event => {
                event.currentTarget.focus({ preventScroll: true })
                if (!active) onNavigate(`/pictures/${item.id}`, { replace: true })
              }}
              onContextMenu={event => onContextMenu(event, item)}
            >
              <img src={`/api/item/snapshot/${item.id}`} alt="" loading="lazy" />
              {cover && <span className="home__diff-rail-cover">首图</span>}
              <span className="home__diff-rail-caption">
                <strong>{String(index + 1).padStart(2, '0')}</strong>
                <small>#{item.id}</small>
              </span>
            </button>
          )
        })}
      </div>
    </aside>
  )
}

export default PictureDiffRail
