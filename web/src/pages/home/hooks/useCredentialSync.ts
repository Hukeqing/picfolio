import { useCallback, useEffect, useRef, useState } from 'react'
import request from '../../../utils/request'
import toast from '../../../utils/toast'

export type SyncStatus = {
  credential_id: string
  provider: string
  version: number
  enabled: boolean
  next_sync_at: number | null
  last_scanned_id: string | null
  config: { v: number; initial_limit: number }
  state: {
    account_key: string | null
    initial_complete: boolean
    attempt_at: number | null
    success_at: number | null
    gap_detected: boolean
    blocked: string | null
    error: string | null
    manual_requested: boolean
  }
}

export default function useCredentialSync(id: string | null, onUnauthorized: () => void, onSaved: () => void) {
  const [status, setStatus] = useState<SyncStatus | null>(null)
  const [enabled, setEnabled] = useState(false)
  const [limit, setLimit] = useState('0')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [conflict, setConflict] = useState(false)
  const sequence = useRef(0)
  const lock = useRef(false)
  const callbacks = useRef({ onUnauthorized, onSaved })
  callbacks.current = { onUnauthorized, onSaved }

  const load = useCallback(async () => {
    const seq = ++sequence.current
    setStatus(null)
    setError('')
    if (!id) return
    const result = await request<SyncStatus>(`/api/credentials/${encodeURIComponent(id)}/sync`, {
      onUnauthorized: () => callbacks.current.onUnauthorized(),
      onError: (message) => { if (seq === sequence.current) setError(message) }
    })
    if (seq !== sequence.current || !result) return
    setStatus(result)
    setEnabled(result.enabled)
    setLimit(String(result.config.initial_limit))
    setConflict(false)
  }, [id])

  useEffect(() => {
    void load()
    return () => { sequence.current++ }
  }, [load])

  const mutate = async (action: 'save' | 'run' | 'reset') => {
    if (!status || !id || lock.current || conflict) return false
    const count = Number(limit)
    if (action === 'save' && (!/^\d+$/.test(limit) || count > 1000)) {
      setError('首次回溯数量应为 0–1000 的整数。')
      return false
    }
    lock.current = true
    setBusy(true)
    setError('')
    try {
      const result = await request<SyncStatus>(`/api/credentials/${encodeURIComponent(id)}/sync${action === 'save' ? '' : `/${action}`}`, {
        method: action === 'save' ? 'PATCH' : 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          expected_version: status.version,
          ...(action === 'save' ? { enabled, initial_limit: count } : action === 'reset' ? { confirm: true } : {})
        }),
        onUnauthorized: () => callbacks.current.onUnauthorized(),
        onError: (message, code) => {
          setError(code === 409 ? `${message}。请重新加载最新状态。` : message)
          if (code === 409) setConflict(true)
        }
      })
      if (!result) return false
      setStatus(result)
      setEnabled(result.enabled)
      setLimit(String(result.config.initial_limit))
      toast(action === 'run' ? '已请求检查更新。' : action === 'reset' ? '同步基线已重设，已有候选和图片保留。' : '动态收集设置已保存。', { type: 'success' })
      callbacks.current.onSaved()
      return true
    } finally {
      lock.current = false
      setBusy(false)
    }
  }

  return { status, enabled, setEnabled, limit, setLimit, busy, error, conflict, load, mutate }
}
