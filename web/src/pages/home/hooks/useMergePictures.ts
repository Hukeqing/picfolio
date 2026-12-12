import { useRef, useState } from 'react'
import request from '../../../utils/request'
import toast from '../../../utils/toast'
import type { ItemSummary } from '../types'
import { getDefaultDiffGroupCoverId, isImageItem, snapshotDiffGroupItems } from '../utils'

export function useMergePictures({ allowed, onUnauthorized, onMerged }: {
  allowed: boolean
  onUnauthorized: () => void
  onMerged: () => Promise<void>
}) {
  const [items, setItems] = useState<ItemSummary[]>([])
  const [targetId, setTargetId] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const submitting = useRef(false)
  const open = (targets: ItemSummary[], preferredId?: number) => {
    if (!allowed || submitting.current || targets.length < 2 || targets.some((item) => !isImageItem(item))) return
    const frozen = snapshotDiffGroupItems(targets)
    setItems(frozen)
    setTargetId(String(frozen.some((item) => item.id === preferredId) ? preferredId : getDefaultDiffGroupCoverId(frozen)))
    setError('')
  }
  const close = () => {
    if (submitting.current) return
    setItems([])
    setError('')
  }
  const submit = async () => {
    if (!allowed || submitting.current || items.length < 2) return
    const target = Number(targetId)
    if (!items.some((item) => item.id === target)) { setError('请选择保留图片。'); return }
    submitting.current = true
    setBusy(true)
    setError('')
    try {
      const result = await request('/api/item/merge', {
        method: 'PUT', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ target_item_id: target, item_ids: items.map((item) => item.id) }),
        expect: 'none', onUnauthorized, onError: setError
      })
      if (!result) return
      setItems([])
      toast('图片已合并，其余图片已移入回收站。', { type: 'success' })
      await onMerged()
    } finally {
      submitting.current = false
      setBusy(false)
    }
  }
  return { allowed, items, targetId, setTargetId, busy, error, open, close, submit }
}
