import { useEffect, useRef, useState } from 'react'
import { removesSimilarityReference } from '../utils'
import request from '../../../utils/request'

export type Match = {
  id: number
  width: number
  height: number
  format: number
  bytes: number
  cover: number | null
  count: number
}
export type SetResult = { score: number; items: Match[] }
type Results = { revision: number; total: number; groups: SetResult[] }
type AnalysisStats = { stats: [number, number, number]; waiting_snapshots: number; failed_snapshots: number }
export type Operation = 'merge_set' | 'restore' | 'ignore' | 'ignore_pair' | 'create' | 'merge' | 'assign' | 'combine' | 'delete'
export type Target = { action: Operation; items: Match[]; primary: number; revision: number; minimum: number }

export function useSimilarImages(reference: number | undefined, onNavigate: (path: string) => void) {
  const [filter, setFilter] = useState({ ignored: false, minimum: 70, recent: false, page: 1, revision: undefined as number | undefined })
  const [data, setData] = useState<Results>()
  const [statsRevision, setStatsRevision] = useState<number>()
  const [progress, setProgress] = useState<AnalysisStats | null>()
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const submitting = useRef(false)
  const unauthorized = useRef(onNavigate)
  unauthorized.current = onNavigate
  const onUnauthorized = () => unauthorized.current('/login')
  const change = (next: Partial<typeof filter>) => {
    if (Object.keys(next).length === 0) setStatsRevision(undefined)
    setData(undefined)
    setError('')
    setFilter(old => ({ ...old, page: 1, revision: undefined, ...next }))
  }
  useEffect(() => {
    let live = true
    const query = new URLSearchParams({ part: 'groups' })
    for (const [key, value] of Object.entries({ ...filter, reference })) {
      if (value !== undefined) query.set(key, String(value))
    }
    void request<Results>(`/api/item/similar?${query}`, {
      timeoutMs: 30000, onUnauthorized, onError: message => { if (live) setError(message) }
    }).then(result => {
      if (!live) return
      if (result && typeof result === 'object') {
        setData(result as Results)
        setStatsRevision((result as Results).revision)
      }
      else setError(old => old || '相似图片加载失败')
    })
    return () => { live = false }
  }, [filter, reference])

  // Render groups first. Pagination and sorting can reuse the same progress.
  const [retry, setRetry] = useState(0)
  useEffect(() => {
    setProgress(undefined)
    if (statsRevision === undefined) return
    let live = true
    void request<AnalysisStats>('/api/item/similar?part=stats', {
      timeoutMs: 30000, onUnauthorized
    }).then(result => {
      if (live) setProgress(result && typeof result === 'object' ? result as AnalysisStats : null)
    })
    return () => { live = false }
  }, [statsRevision, retry])

  const submit = async (target: Target, fail: (message: string) => void) => {
    if (submitting.current) return false
    submitting.current = true
    setBusy(true)
    const { action, items, primary, revision, minimum } = target
    const groups = items.filter(i => i.cover).map(i => i.cover!)
    const ordinary = items.filter(i => !i.cover).map(i => i.id)
    const ids = items.map(i => action === 'ignore' || action === 'assign' ? i.cover ?? i.id : i.id)
    let path = '/api/item/similar'
    let payload: object = { action, ids, revision, minimum, keep: primary }
    if (action === 'create') {
      path = '/api/diff-group/create'
      payload = { cover_item_id: primary, item_ids: ordinary }
    } else if (action === 'merge') {
      path = '/api/diff-group/merge'
      payload = { cover_item_id: primary, group_cover_ids: groups, item_ids: ordinary }
    } else if (action === 'assign') {
      payload = { action, ids, revision, minimum, keep: groups[0] }
    } else if (action === 'combine') {
      path = `/api/item/merge?similarity_revision=${revision}`
      payload = { target_item_id: primary, item_ids: ids }
    } else if (action === 'delete') path = `/api/item/${primary}?similarity_revision=${revision}`
    try {
      const result = await request(path, {
        method: action === 'delete' ? 'DELETE' : 'PUT',
        headers: { 'Content-Type': 'application/json', 'X-Picfolio-Trace-Id': crypto.randomUUID?.() ?? String(Date.now()) },
        body: action === 'delete' ? undefined : JSON.stringify(payload),
        expect: 'none', onUnauthorized, onError: fail
      })
      if (result && removesSimilarityReference(reference, action, ids, primary)) {
        onNavigate('/similar')
      } else if (result) change({ page: data?.groups.length === 1 ? Math.max(1, filter.page - 1) : filter.page })
      return !!result
    } finally {
      submitting.current = false
      setBusy(false)
    }
  }
  return { filter, data, change, error, busy, submit, progress, retryStats: () => setRetry(value => value + 1) }
}
