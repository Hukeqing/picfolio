import { useCallback, useRef, useState } from 'react'
import request from '../../../utils/request'
import toast from '../../../utils/toast'
import type { CurrentUser } from '../../../App'
import type { ItemTag } from '../types'
import { getCommonBatchTagIds, prepareItemTagUpdate } from '../utils'

type Params = {
  currentUser: CurrentUser | null | undefined
  selectedItemId: number | null
  isCreatingItemTag: boolean
  onNavigate: (path: string) => void
  fetchItemTags: (itemId: number) => Promise<void>
}

export const useItemTagDialog = ({ currentUser, selectedItemId, isCreatingItemTag, onNavigate, fetchItemTags }: Params) => {
  const [isLoadingBatchItemTags, setIsLoadingBatchItemTags] = useState(false)
  const [isAddItemTagDialogOpen, setIsAddItemTagDialogOpen] = useState(false)
  const [addItemTagIds, setAddItemTagIds] = useState<string[]>([])
  const [addItemTagError, setAddItemTagError] = useState('')
  const [isAddingItemTags, setIsAddingItemTags] = useState(false)
  const [addItemTagTargetIds, setAddItemTagTargetIds] = useState<number[]>([])
  const [initialTagIds, setInitialTagIds] = useState<string[] | null>(null)
  const saving = useRef(false)
  const batchRequestIdRef = useRef(0)

  const getItemTagsForBatch = useCallback(async (itemIds: number[], requestId: number) => {
    if (!currentUser || itemIds.length === 0) return null
    setIsLoadingBatchItemTags(true)
    setAddItemTagError('')
    try {
      const data = await request<Array<{ item_id?: number; itemId?: number; tags?: ItemTag[] }> | Record<string, ItemTag[]>>(
        '/api/item/tags/batch/list',
        {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ item_ids: itemIds }),
          onUnauthorized: () => onNavigate('/login'),
          onError: (message) => {
            if (requestId === batchRequestIdRef.current) setAddItemTagError(message)
          }
        }
      )
      if (!data) return null
      const commonTagIds = getCommonBatchTagIds(data, itemIds)
      if (!commonTagIds) {
        if (requestId === batchRequestIdRef.current) {
          setAddItemTagError('标签数据不完整，请重新打开后再试。')
        }
        return null
      }
      return { commonTagIds }
    } finally {
      if (requestId === batchRequestIdRef.current) {
        setIsLoadingBatchItemTags(false)
      }
    }
  }, [currentUser, onNavigate])

  const openAddItemTagDialog = (targetIds?: number[]) => {
    setInitialTagIds(null)
    setAddItemTagIds([])
    setAddItemTagError('')
    const nextTargetIds = targetIds?.filter((id) => Number.isFinite(id)) ?? (selectedItemId !== null ? [selectedItemId] : [])
    setAddItemTagTargetIds(nextTargetIds)
    setIsAddItemTagDialogOpen(true)
    const requestId = ++batchRequestIdRef.current
    void getItemTagsForBatch(nextTargetIds, requestId).then((result) => {
      if (requestId !== batchRequestIdRef.current || !result) return
      setInitialTagIds(result.commonTagIds)
      setAddItemTagIds(result.commonTagIds)
    })
  }

  const closeAddItemTagDialog = () => {
    if (isAddingItemTags || isCreatingItemTag) return
    batchRequestIdRef.current += 1
    setInitialTagIds(null)
    setIsAddItemTagDialogOpen(false)
    setAddItemTagError('')
    setAddItemTagTargetIds([])
    setIsLoadingBatchItemTags(false)
  }

  const resetAddItemTagDialog = useCallback(() => {
    batchRequestIdRef.current += 1
    setInitialTagIds(null)
    setIsAddItemTagDialogOpen(false)
    setAddItemTagIds([])
    setAddItemTagError('')
    setIsAddingItemTags(false)
    setAddItemTagTargetIds([])
    setIsLoadingBatchItemTags(false)
  }, [])

  const tagUpdate = prepareItemTagUpdate(addItemTagTargetIds, initialTagIds, addItemTagIds)
  const handleAddItemTags = async () => {
    if (!currentUser || !tagUpdate || !(tagUpdate.added || tagUpdate.removed) || saving.current || isCreatingItemTag) return
    saving.current = true
    setAddItemTagError('')
    setIsAddingItemTags(true)
    try {
      const result = await request('/api/item/tags/batch', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(tagUpdate.body),
        onUnauthorized: () => onNavigate('/login'),
        onError: (message) => setAddItemTagError(message),
        expect: 'none'
      })
      if (result) {
        setIsAddItemTagDialogOpen(false)
        setAddItemTagIds([])
        toast(addItemTagTargetIds.length > 1 ? '批量标签已更新。' : '标签已更新。', { type: 'success' })
        if (selectedItemId !== null && addItemTagTargetIds.includes(selectedItemId)) await fetchItemTags(selectedItemId)
      }
    } finally {
      saving.current = false
      setIsAddingItemTags(false)
    }
  }

  return {
    tagUpdate,
    isLoadingBatchItemTags,
    isAddItemTagDialogOpen,
    addItemTagIds,
    setAddItemTagIds,
    addItemTagError,
    isAddingItemTags,
    addItemTagTargetIds,
    openAddItemTagDialog,
    closeAddItemTagDialog,
    resetAddItemTagDialog,
    handleAddItemTags
  }
}
