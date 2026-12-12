import { useCallback, useMemo, useState } from 'react'
import type { ItemSummary } from '../types'
import { applyPictureSelection, retainPictureSelection, type PictureSelectionOptions } from '../utils'

export const usePicturesSelection = (imageItems: ItemSummary[]) => {
  const [selectedListItemIds, setSelectedListItemIds] = useState<number[]>([])
  const [selectionAnchorId, setSelectionAnchorId] = useState<number | null>(null)
  const selectedListItemIdSet = useMemo(() => new Set(selectedListItemIds), [selectedListItemIds])
  const selectedListItems = useMemo(
    () => imageItems.filter((item) => selectedListItemIdSet.has(item.id)),
    [imageItems, selectedListItemIdSet]
  )

  const updateSelection = useCallback((itemId: number, options?: PictureSelectionOptions) => {
    const result = applyPictureSelection(
      imageItems.map((item) => item.id),
      selectedListItemIds,
      selectionAnchorId,
      itemId,
      options
    )
    setSelectedListItemIds(result.selectedIds)
    setSelectionAnchorId(result.anchorId)
  }, [imageItems, selectedListItemIds, selectionAnchorId])

  const selectSingleListItem = useCallback((itemId: number) => {
    updateSelection(itemId)
  }, [updateSelection])

  const handleListItemSelection = useCallback((itemId: number, options?: PictureSelectionOptions) => {
    updateSelection(itemId, options)
  }, [updateSelection])

  const retainSelectedItems = useCallback((availableIds: Set<number>) => {
    setSelectedListItemIds((prev) => retainPictureSelection(prev, availableIds))
  }, [])

  return {
    selectedListItemIds,
    selectedListItems,
    selectedListItemIdSet,
    handleListItemSelection,
    retainSelectedItems,
    selectSingleListItem
  }
}
