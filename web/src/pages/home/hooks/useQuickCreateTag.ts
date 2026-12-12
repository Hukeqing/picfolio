import { useRef, useState } from 'react'
import request from '../../../utils/request'
import toast from '../../../utils/toast'
import { createdTagId } from '../tagAliasSuggestions'
import type { TagMatch } from '../tagAliasSuggestions'

/** Creation changes the shared tag catalog; binding remains in the caller's draft. */
export function useQuickCreateTag(onTagsChange: () => Promise<void>, onNavigate: (path: string) => void) {
  const [creating, setCreating] = useState(false)
  const lock = useRef(false)
  const create = async (rawName: string): Promise<string | null> => {
    const name = rawName.trim()
    if (!name || lock.current) return null
    if (Array.from(name).length > 200) {
      toast('标签名称最多 200 字。', { type: 'warning' })
      return null
    }
    lock.current = true
    setCreating(true)
    const onUnauthorized = () => onNavigate('/login')
    try {
      const saved = await request('/api/tag/add', {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ name, parent_id: null }), expect: 'none', onUnauthorized
      })
      if (!saved) return null
      await onTagsChange()
      const matches = await request<TagMatch[]>('/api/tag/match', {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ terms: [name] }), onUnauthorized
      })
      const id = createdTagId(matches, name)
      if (id === null) {
        toast('标签已新建，请搜索并手动选中，勿重复新建。', { type: 'warning' })
        return null
      }
      toast('标签已新建并选中，保存后应用到图片。', { type: 'success' })
      return String(id)
    } finally {
      lock.current = false
      setCreating(false)
    }
  }
  return { create, creating }
}
