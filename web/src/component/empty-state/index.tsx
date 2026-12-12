import type { ReactNode } from 'react'
import './style.css'

type EmptyStateKind = 'collection' | 'history' | 'pictures' | 'trash' | 'channels' | 'tags' | 'tasks' | 'search'
type Props = { message: string; kind?: EmptyStateKind; compact?: boolean; action?: ReactNode; className?: string }

const icons: Record<EmptyStateKind, ReactNode> = {
  collection: <><path d="M8 13h32l-3 17a4 4 0 0 1-4 3.5H15A4 4 0 0 1 11 30L8 13Z" /><path d="M8 21h9l2.2 4h9.6l2.2-4h9M18 13V9.5h12V13" /></>,
  history: <><circle cx="24" cy="24" r="14" /><path d="M24 16v8l5 3M15 10l-3-1v4" /></>,
  pictures: <><rect x="9" y="11" width="30" height="26" rx="4" /><circle cx="19" cy="19" r="2.5" /><path d="m11 32 8-8 6 6 4-4 8 8" /></>,
  trash: <><path d="M12 15h24M20 11h8M16 15l1.5 19h13L32 15M21 20v9M27 20v9" /></>,
  channels: <><path d="M11 24c0-3 2.5-5.5 5.5-5.5h4v11h-4A5.5 5.5 0 0 1 11 24ZM20.5 19l12-5v20l-12-5M16 30l2 6h5l-2-6M36 20l3-2M36 28l3 2" /></>,
  tags: <><path d="M10 13v10l13 13a3 3 0 0 0 4 0l9-9a3 3 0 0 0 0-4L23 10H13a3 3 0 0 0-3 3Z" /><circle cx="17" cy="17" r="1.8" /></>,
  tasks: <><rect x="11" y="10" width="26" height="29" rx="4" /><path d="M18 19h12M18 25h12M18 31h8M19 10V8M29 10V8" /></>,
  search: <><circle cx="21" cy="21" r="10" /><path d="m28.5 28.5 7 7" /></>
}

export default function EmptyState({ message, kind = 'collection', compact = false, action, className = '' }: Props) {
  return <div className={`k-empty-state${compact ? ' k-empty-state--compact' : ''}${className ? ` ${className}` : ''}`}>
    <div className="k-empty-state__icon" aria-hidden="true"><svg viewBox="0 0 48 48" fill="none">{icons[kind]}</svg></div>
    <p className="k-empty-state__message">{message}</p>
    {action ? <div className="k-empty-state__action">{action}</div> : null}
  </div>
}
