import { useMemo, useRef, useState } from 'react'
import request from '../../../utils/request'
import toast from '../../../utils/toast'
import type { TagTreeNode } from '../types'
import { toTagOptions } from '../utils'

export function useTagBatchParent(tree: TagTreeNode[], refresh: () => Promise<void>, onNavigate: (path: string) => void) {
  const [operation, setOperation] = useState<'parent' | 'merge'>('parent')
  const [keepId, setKeepId] = useState<number | null>(null)
  const [selected, setSelected] = useState<number[]>([])
  const [targets, setTargets] = useState<TagTreeNode[] | null>(null)
  const [parentId, setParentId] = useState<number | null>(null)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState('')
  const lock = useRef(false)
  const options = useMemo(() => {
    const excluded = new Set(targets?.map((tag) => tag.id))
    const prune = (nodes: TagTreeNode[]): TagTreeNode[] => nodes.filter((node) => !excluded.has(node.id))
      .map((node) => ({ ...node, children: prune(node.children ?? []) }))
    return [{ key: 'root', label: '无上级（顶层标签）' }, ...toTagOptions(prune(tree))]
  }, [tree, targets])
  const toggle = (id: number) => {
    if (targets) return
    setSelected((current) => current.includes(id) ? current.filter((key) => key !== id) : [...current, id])
  }
  const clear = () => { if (!targets) setSelected([]) }
  const selectSingle = (id: number) => { if (!targets) setSelected([id]) }
  const prepare = (mode: 'parent' | 'merge') => {
    const chosen: TagTreeNode[] = []
    const visit = (nodes: TagTreeNode[]) => nodes.forEach((node) => {
      if (selected.includes(node.id)) chosen.push(node)
      visit(node.children ?? [])
    })
    visit(tree)
    if (!chosen.length) return
    if (chosen.length !== selected.length) {
      toast('部分所选标签已不可用，请清空后重新选择。', { type: 'warning' })
      return
    }
    if (chosen.length > 1000) {
      toast('一次最多修改 1000 个标签。', { type: 'warning' })
      return
    }
    if (mode === 'merge' && chosen.length < 2) return
    setOperation(mode)
    setKeepId(Math.min(...chosen.map((tag) => tag.id)))
    setTargets(chosen)
    setParentId(chosen.every((node) => node.parent_id === chosen[0].parent_id) ? chosen[0].parent_id ?? null : null)
    setError('')
  }
  const open = () => prepare('parent')
  const openMerge = () => prepare('merge')
  const close = () => { if (!lock.current) setTargets(null) }
  const save = async () => {
    if (!targets?.length || lock.current) return
    lock.current = true
    setSaving(true)
    setError('')
    try {
      const merging = operation === 'merge'
      const result = await request(merging ? '/api/tag/merge' : '/api/tag/parents/batch', {
        method: 'PUT', headers: { 'Content-Type': 'application/json' }, expect: 'none',
        body: JSON.stringify(merging
          ? { tag_ids: targets.map((tag) => tag.id), target_tag_id: keepId }
          : { tag_ids: targets.map((tag) => tag.id), parent_id: parentId }),
        onUnauthorized: () => onNavigate('/login'), onError: setError
      })
      if (!result) return
      setTargets(null)
      setSelected(merging && keepId !== null ? [keepId] : [])
      toast(merging ? '标签已合并。' : '已批量更改上级标签。', { type: 'success' })
      await refresh()
    } finally { lock.current = false; setSaving(false) }
  }
  return { operation, keepId, setKeepId, openMerge, selected, toggle, clear, selectSingle, open, close, targets, parentId, setParentId, options, saving, error, save }
}
export type TagBatchParent = ReturnType<typeof useTagBatchParent>
