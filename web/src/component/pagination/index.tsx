import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { getPageEntries, getPagesFromGap } from './pages'
import type { PageGap } from './pages'
import './style.css'

type PaginationProps = {
  page: number
  totalPages: number
  onPageChange: (page: number) => void
  label?: string
}

export default function Pagination({ page, totalPages, onPageChange, label = '分页' }: PaginationProps) {
  const [expanded, setExpanded] = useState<number[]>([])
  const navigationRef = useRef<HTMLElement>(null)
  const focusPage = useRef<number | null>(null)

  useEffect(() => { setExpanded([]) }, [page])

  useLayoutEffect(() => {
    if (focusPage.current === null) return
    navigationRef.current?.querySelector<HTMLButtonElement>(`[data-page="${focusPage.current}"]`)?.focus({ preventScroll: true })
    focusPage.current = null
  }, [expanded])

  if (totalPages < 2) return null

  const currentPage = Math.max(1, Math.min(page, totalPages))
  const expand = (gap: PageGap) => {
    focusPage.current = gap.start
    const shown = getPagesFromGap(gap)
    setExpanded(previous => [...previous, ...shown])
  }

  return (
    <nav className="k-pagination" aria-label={label} ref={navigationRef}>
      {getPageEntries(currentPage, totalPages, expanded).map(entry => typeof entry === 'number' ? (
        <button type="button" className="k-pagination__page" key={entry} data-page={entry}
          aria-label={`第 ${entry} 页`} aria-current={entry === currentPage ? 'page' : undefined}
          onClick={() => { if (entry !== currentPage) onPageChange(entry) }}>
          {entry}
        </button>
      ) : (
        <button type="button" className="k-pagination__page" key={`${entry.start}-${entry.end}`}
          aria-label={entry.start === entry.end ? `展开第 ${entry.start} 页` : `展开第 ${entry.start} 到 ${entry.end} 页`}
          onClick={() => expand(entry)}>
          …
        </button>
      ))}
    </nav>
  )
}
