import type { ContextMenuAction } from '../../../component/context-menu'
import type { ItemSummary } from '../types'

type Params = {
  item: ItemSummary
  selectedListItemIds: number[]
  selectedListItemIdSet: Set<number>
  canBatchAddItemTag: boolean
  openAddItemTagDialog: (targetIds?: number[]) => void
}

export const getPictureTagContextMenuAction = ({
  item,
  selectedListItemIds,
  selectedListItemIdSet,
  canBatchAddItemTag,
  openAddItemTagDialog
}: Params): ContextMenuAction | null => {
  if (!canBatchAddItemTag) return null
  const targetIds = selectedListItemIdSet.has(item.id) ? selectedListItemIds : [item.id]
  if (targetIds.length === 0) return null
  return {
    key: `batch-add-tag-${item.id}`,
    label: targetIds.length > 1 ? '批量编辑标签' : '编辑标签',
    onClick: () => openAddItemTagDialog(targetIds)
  }
}
