import EmptyState from '../../component/empty-state'
import { navigateInternalLink } from '../../utils/navigation'
import { useCallback, useEffect, useState } from 'react'
import Button from '../../component/button'
import request from '../../utils/request'
import toast from '../../utils/toast'
import './style.css'

type Intake = {
  id: number
  provider?: string | null
  destination?: string
  source_url?: string
  status?: string
  item_id?: number | null
  error?: string | null
  attempt_count?: number
  max_attempts?: number
  next_retry_at?: number | null
  created_at?: number
}

type Props = {
  onNavigate: (path: string) => void
  currentUser: { role: string } | null | undefined
}

const activeStatuses = new Set(['queued', 'retrying', 'downloading', 'staged', 'importing'])
const formatTime = (timestamp?: number | null) => timestamp ? new Date(timestamp * 1000).toLocaleString() : '—'

export default function IntakesPage({ onNavigate, currentUser }: Props) {
  const [intakes, setIntakes] = useState<Intake[]>([])
  const [isLoading, setIsLoading] = useState(false)
  const [retryingId, setRetryingId] = useState<number | null>(null)

  const load = useCallback(async () => {
    setIsLoading(true)
    try {
      const result = await request<Intake[]>('/api/intakes', { onUnauthorized: () => onNavigate('/login') })
      if (Array.isArray(result)) setIntakes(result)
    } finally {
      setIsLoading(false)
    }
  }, [onNavigate])

  useEffect(() => { void load() }, [load])
  useEffect(() => {
    if (!intakes.some((intake) => activeStatuses.has(intake.status ?? ''))) return
    const timer = window.setInterval(() => void load(), 10_000)
    return () => window.clearInterval(timer)
  }, [intakes, load])

  const retry = async (id: number) => {
    setRetryingId(id)
    try {
      const result = await request<Intake>(`/api/intakes/${id}/retry`, { method: 'POST', onUnauthorized: () => onNavigate('/login') })
      if (!result) return
      toast('内容已重新加入处理队列。', { type: 'success' })
      await load()
    } finally {
      setRetryingId(null)
    }
  }

  if (currentUser?.role !== 'ADMIN') {
    return <main className="intakes-page"><p className="intakes-page__empty">仅管理员可以查看收集内容。</p></main>
  }

  return <main className="intakes-page">
    <header className="intakes-page__header">
      <div><p className="intakes-page__eyebrow">拾绘 Picfolio</p><h1>收集</h1><p>查看外部内容处理记录。失败内容会保留并自动退避重试，不会被后续内容覆盖。</p></div>
      <div className="intakes-page__actions"><Button variant="neutral" onClick={() => onNavigate('/settings')}>返回设置</Button><Button variant="primary" status={isLoading ? 'loading' : 'normal'} onClick={() => void load()}>刷新</Button></div>
    </header>
    <section className="intakes-page__panel">
      <div className="intakes-page__summary"><strong>内容记录 {intakes.length}</strong><span>活动中的内容每 10 秒自动刷新</span></div>
      {intakes.length === 0 && !isLoading ? <EmptyState kind="collection" message="尚无内容记录" /> : null}
      {intakes.length > 0 ? <div className="intakes-page__table-wrap"><table className="intakes-page__table"><thead><tr><th>内容</th><th>状态</th><th>来源</th><th>尝试</th><th>结果</th><th>操作</th></tr></thead><tbody>{intakes.map((intake) => <tr key={intake.id}><td><strong>#{intake.id}</strong><span>{intake.provider ?? '外部媒体'} · {formatTime(intake.created_at)}</span></td><td><em className={`intakes-page__status is-${intake.status ?? 'unknown'}`}>{intake.status ?? 'unknown'}</em>{intake.error ? <small>{intake.error}</small> : null}</td><td><a href={intake.source_url} target="_blank" rel="noreferrer">{intake.source_url ?? '—'}</a></td><td>{intake.attempt_count ?? 0} / {intake.max_attempts ?? 3}{intake.next_retry_at ? <span>下次：{formatTime(intake.next_retry_at)}</span> : null}</td><td>{intake.item_id ? <a href={`/pictures/${intake.item_id}`} onClick={(event) => navigateInternalLink(event, `/pictures/${intake.item_id}`, onNavigate)}>图片 #{intake.item_id}</a> : '—'}</td><td>{intake.status === 'failed' ? <Button variant="neutral" status={retryingId === intake.id ? 'loading' : 'normal'} onClick={() => void retry(intake.id)}>重试</Button> : '—'}</td></tr>)}</tbody></table></div> : null}
    </section>
  </main>
}
