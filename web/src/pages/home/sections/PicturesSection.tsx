import Loading from '../../../component/loading'
import EmptyState from '../../../component/empty-state'
import MergePicturesDialog from './MergePicturesDialog'
import type { useMergePictures } from '../hooks/useMergePictures'
import { useQuickCreateTag } from '../hooks/useQuickCreateTag'
import TagAliasEditor from './TagAliasEditor'
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { ChangeEvent, Dispatch, MouseEvent as ReactMouseEvent, Ref, RefObject, SetStateAction } from 'react'
import Button from '../../../component/button'
import { useContextMenu } from '../../../component/context-menu'
import type { ContextMenuItem } from '../../../component/context-menu'
import Dialog from '../../../component/dialog'
import InputField from '../../../component/input-field'
import SelectField from '../../../component/select-field'
import Tag from '../../../component/tag'
import TimePicker from '../../../component/time-picker'
import type { SelectFieldOption, SelectFieldValue } from '../../../component/select-field'
import { copyImagesToClipboard, downloadFile } from '../../../utils/request'
import type { ItemDetail, ItemFilters, ItemSummary, ItemTag } from '../types'
import {
  formatDateOnly,
  formatBinarySize,
  formatDateTime,
  getDiffGroupActionState,
  snapshotDiffGroupItems,
  getListItemDeleteActionState,
  isDiffCoverItem,
  canFindSimilar,
  orderOptions
} from '../utils'
import type { PicturesDisplayMode } from '../hooks/usePicturesSection'
import PicturesToolbar from './PicturesToolbar'
import { getPictureTagContextMenuAction } from './getPictureTagContextMenuAction'
import PicturePreview from './PicturePreview'
import PictureCard from './PictureCard'
import PictureDetailMedia from './PictureDetailMedia'
import PictureDetailMetadata from './PictureDetailMetadata'
import PictureDetailTags from './PictureDetailTags'
import PictureDetailSources from './PictureDetailSources'
import PictureDetailHero from './PictureDetailHero'
import PictureSourceDialog from './PictureSourceDialog'
import DeletePictureDialog from './DeletePictureDialog'
import CreateDiffGroupDialog from './CreateDiffGroupDialog'

const MenuDownloadIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="M8 2.5v7" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
    <path d="m5.25 7.75 2.75 2.75 2.75-2.75" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
    <path d="M3.5 12.5h9" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
  </svg>
)

const MenuCopyIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <rect x="5.5" y="2.5" width="7.5" height="9" rx="1.25" stroke="currentColor" strokeWidth="1.25" />
    <path d="M10.5 11.5v1.25A1.75 1.75 0 0 1 8.75 14.5h-5A1.75 1.75 0 0 1 2 12.75V6.25A1.75 1.75 0 0 1 3.75 4.5H5.5" stroke="currentColor" strokeWidth="1.25" strokeLinecap="round" />
  </svg>
)

const MenuMergeIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="M3 2v3c0 2 5 2 5 4v4M13 2v3c0 2-5 2-5 4m-2.5 2 2.5 2.5 2.5-2.5" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
)

const MenuDetailIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="M3.5 3.5h9v9h-9z" stroke="currentColor" strokeWidth="1.25" />
    <path d="M5.5 6h5M5.5 8h5M5.5 10h3" stroke="currentColor" strokeWidth="1.25" strokeLinecap="round" />
  </svg>
)

const MenuRemoveIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="M4 4h8" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
    <path d="M6 4v-1h4v1" stroke="currentColor" strokeWidth="1.25" strokeLinecap="round" />
    <path d="M5 5.5 5.6 12h4.8L11 5.5" stroke="currentColor" strokeWidth="1.25" strokeLinejoin="round" />
    <path d="M7 7.2v3.1M9 7.2v3.1" stroke="currentColor" strokeWidth="1.25" strokeLinecap="round" />
  </svg>
)

const MenuCoverIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="M8 2.5 9.8 6h3.7L10.5 8.2 11.9 12 8 9.9 4.1 12 5.5 8.2 2.5 6h3.7L8 2.5Z" stroke="currentColor" strokeWidth="1.15" strokeLinejoin="round" />
  </svg>
)

const DiffGroupIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <rect x="2.5" y="4" width="7" height="7" rx="1.5" stroke="currentColor" strokeWidth="1.25" />
    <rect x="6.5" y="2.5" width="7" height="7" rx="1.5" stroke="currentColor" strokeWidth="1.25" />
  </svg>
)

type PicturesSectionProps = {
  onNavigate: (path: string, options?: { replace?: boolean }) => void
  onToggleNavDrawer: () => void
  contentRef: Ref<HTMLDivElement>
  uploadInputRef: RefObject<HTMLInputElement>
  masonryRef: Ref<HTMLDivElement>
  selectedItemId: number | null
  selectedListItemIds: number[]
  selectedListItems: ItemSummary[]
  selectedItem?: ItemDetail
  selectedItemPreviewSrc: string
  tagNameMap: Map<string, string>
  onTagsChange: () => Promise<void>
  canCreateTags: boolean
  tagOptions: SelectFieldOption[]
  parentSelectOptions: SelectFieldOption[]
  filters: ItemFilters
  setFilters: Dispatch<SetStateAction<ItemFilters>>
  filterByDetailTag: (tagId: number) => void
  canManageDetailTags: boolean
  onEditDetailTag: (tagId: number, mode: 'name' | 'parent' | 'aliases') => void
  isTagDefinitionEditOpen: boolean
  canUploadImage: boolean
  canBatchAddItemTag: boolean
  canDeleteItem: boolean
  canCreateDiffGroup: boolean
  canEditItemName: boolean
  canAddItemTag: boolean
  canUpdateSourceUrl: boolean
  itemTags: ItemTag[]
  isLoadingItemTags: boolean
  tagUpdate: { added: number; removed: number } | null
  isLoadingBatchItemTags: boolean
  itemTagsError: string
  deletingItemTagIds: Record<number, boolean>
  isAddItemTagDialogOpen: boolean
  addItemTagIds: string[]
  setAddItemTagIds: Dispatch<SetStateAction<string[]>>
  addItemTagError: string
  isAddingItemTags: boolean
  addItemTagTargetIds: number[]
  isCreateItemTagDialogOpen: boolean
  createItemTagAliases: string[]
  setCreateItemTagAliases: Dispatch<SetStateAction<string[]>>
  createItemTagName: string
  setCreateItemTagName: Dispatch<SetStateAction<string>>
  createItemTagParentId: number | null
  setCreateItemTagParentId: Dispatch<SetStateAction<number | null>>
  isCreatingItemTag: boolean
  refreshSelectedItem: () => Promise<void>
  fetchItemTags: (id: number) => Promise<void>
  isLoadingSelectedItem: boolean
  selectedItemError: string
  isDetailPanelOpen: boolean
  setIsDetailPanelOpen: Dispatch<SetStateAction<boolean>>
  isEditingName: boolean
  nameDraft: string
  setNameDraft: Dispatch<SetStateAction<string>>
  nameError: string
  isSavingName: boolean
  isSourceUrlDialogOpen: boolean
  sourceUrlDrafts: string[]
  sourceUrlInput: string
  setSourceUrlInput: Dispatch<SetStateAction<string>>
  sourceUrlError: string
  isSavingSourceUrl: boolean
  isDeleteItemDialogOpen: boolean
  deleteItemTarget: ItemSummary | null
  isDeletingItem: boolean
  isCreateDiffGroupDialogOpen: boolean
  mergePictures: ReturnType<typeof useMergePictures>
  createDiffGroupItems: ItemSummary[]
  createDiffGroupCoverId: string
  setCreateDiffGroupCoverId: Dispatch<SetStateAction<string>>
  createDiffGroupError: string
  isCreatingDiffGroup: boolean
  selectedDiffGroupCoverItem: ItemSummary | null
  removeFromDiffGroup: (itemId: number) => Promise<void>
  dissolveDiffGroup: (itemId: number) => Promise<void>
  canReorderDiffGroup: boolean
  moveDiffMember: (id: number, step: -1 | 1) => Promise<void>
  changeDiffGroupCover: (currentCoverId: number, newCoverItemId: number) => Promise<void>
  assignItemsToDiffGroup: (diffCoverId: number, itemIds: number[]) => Promise<void>
  itemListWidth: number
  setItemListWidth: Dispatch<SetStateAction<number>>
  itemListWidthMin: number
  itemListWidthMax: number
  displayMode: PicturesDisplayMode
  setDisplayMode: Dispatch<SetStateAction<PicturesDisplayMode>>
  isFilterDialogOpen: boolean
  filterTagIds: string[]
  setFilterTagIds: Dispatch<SetStateAction<string[]>>
  filterStartTime: string
  setFilterStartTime: Dispatch<SetStateAction<string>>
  filterEndTime: string
  setFilterEndTime: Dispatch<SetStateAction<string>>
  filterError: string
  loadedImageIds: Record<number, boolean>
  failedImageIds: Record<number, boolean>
  isUploadingImage: boolean
  imageItems: ItemSummary[]
  masonryColumnItems: ItemSummary[][]
  renderColumnWidth: number
  rowLayouts: Array<{
    height: number
    items: Array<{
      item: ItemSummary
      width: number
      height: number
    }>
  }>
  isLoadingItems: boolean
  itemsError: string
  isLoadingMore: boolean
  hasMoreItems: boolean
  isLoadingTags: boolean
  loadItems: (page: number, append: boolean) => Promise<void>
  deleteItemTag: (itemId: number, tagId: number) => Promise<void>
  handleUploadImage: (event: ChangeEvent<HTMLInputElement>) => Promise<void>
  handleListItemSelection: (itemId: number, options?: {
    shiftKey?: boolean
    metaKey?: boolean
    ctrlKey?: boolean
  }) => void
  triggerUploadPicker: () => void
  handleImageRef: (id: number) => (node: HTMLImageElement | null) => void
  markImageLoaded: (id: number) => void
  markImageFailed: (id: number) => void
  openAddItemTagDialog: (targetIds?: number[]) => void
  closeAddItemTagDialog: () => void
  openCreateItemTagDialog: () => void
  closeCreateItemTagDialog: () => void
  handleAddItemTags: () => Promise<void>
  handleCreateTagFromPictures: () => Promise<void>
  startEditName: () => void
  cancelEditName: () => void
  saveItemName: () => Promise<void>
  startEditSourceUrl: () => void
  cancelEditSourceUrl: () => void
  openDeleteItemDialog: (item?: ItemSummary) => void
  closeDeleteItemDialog: () => void
  openCreateDiffGroupDialog: (items: ItemSummary[]) => void
  closeCreateDiffGroupDialog: () => void
  createDiffGroup: () => Promise<void>
  saveSourceUrl: () => Promise<void>
  handleDeleteItem: () => Promise<void>
  addSourceUrlDraft: () => void
  removeSourceUrlDraft: (value: string) => void
  openFilterDialog: () => void
  closeFilterDialog: () => void
  resetFilterDraft: () => void
  applyFilter: () => void
}

const PicturesSection = ({
  onNavigate,
  onToggleNavDrawer,
  contentRef,
  uploadInputRef,
  masonryRef,
  selectedItemId,
  selectedListItemIds,
  selectedListItems,
  selectedItem,
  selectedItemPreviewSrc,
  tagNameMap,
  onTagsChange,
  canCreateTags,
  tagOptions,
  parentSelectOptions,
  filters,
  setFilters,
  filterByDetailTag,
  canManageDetailTags,
  onEditDetailTag,
  isTagDefinitionEditOpen,
  canUploadImage,
  canBatchAddItemTag,
  canDeleteItem,
  canCreateDiffGroup,
  canEditItemName,
  canAddItemTag,
  canUpdateSourceUrl,
  itemTags,
  isLoadingItemTags,
  tagUpdate,
  isLoadingBatchItemTags,
  itemTagsError,
  deletingItemTagIds,
  isAddItemTagDialogOpen,
  addItemTagIds,
  setAddItemTagIds,
  addItemTagError,
  isAddingItemTags,
  addItemTagTargetIds,
  isCreateItemTagDialogOpen,
  createItemTagAliases,
  setCreateItemTagAliases,
  createItemTagName,
  setCreateItemTagName,
  createItemTagParentId,
  setCreateItemTagParentId,
  isCreatingItemTag,
  refreshSelectedItem,
  fetchItemTags,
  isLoadingSelectedItem,
  selectedItemError,
  isDetailPanelOpen,
  setIsDetailPanelOpen,
  isEditingName,
  nameDraft,
  setNameDraft,
  nameError,
  isSavingName,
  isSourceUrlDialogOpen,
  sourceUrlDrafts,
  sourceUrlInput,
  setSourceUrlInput,
  sourceUrlError,
  isSavingSourceUrl,
  isDeleteItemDialogOpen,
  deleteItemTarget,
  isDeletingItem,
  isCreateDiffGroupDialogOpen,
  mergePictures,
  createDiffGroupItems,
  createDiffGroupCoverId,
  setCreateDiffGroupCoverId,
  createDiffGroupError,
  isCreatingDiffGroup,
  selectedDiffGroupCoverItem,
  removeFromDiffGroup,
  dissolveDiffGroup,
  canReorderDiffGroup,
  moveDiffMember,
  changeDiffGroupCover,
  assignItemsToDiffGroup,
  itemListWidth,
  setItemListWidth,
  itemListWidthMin,
  itemListWidthMax,
  displayMode,
  setDisplayMode,
  isFilterDialogOpen,
  filterTagIds,
  setFilterTagIds,
  filterStartTime,
  setFilterStartTime,
  filterEndTime,
  setFilterEndTime,
  filterError,
  loadedImageIds,
  failedImageIds,
  isUploadingImage,
  imageItems,
  masonryColumnItems,
  renderColumnWidth,
  rowLayouts,
  isLoadingItems,
  itemsError,
  isLoadingMore,
  hasMoreItems,
  isLoadingTags,
  loadItems,
  deleteItemTag,
  handleUploadImage,
  handleListItemSelection,
  triggerUploadPicker,
  handleImageRef,
  markImageLoaded,
  markImageFailed,
  openAddItemTagDialog,
  closeAddItemTagDialog,
  openCreateItemTagDialog,
  closeCreateItemTagDialog,
  handleAddItemTags,
  handleCreateTagFromPictures,
  startEditName,
  cancelEditName,
  saveItemName,
  startEditSourceUrl,
  cancelEditSourceUrl,
  openDeleteItemDialog,
  closeDeleteItemDialog,
  openCreateDiffGroupDialog,
  closeCreateDiffGroupDialog,
  createDiffGroup,
  saveSourceUrl,
  handleDeleteItem,
  addSourceUrlDraft,
  removeSourceUrlDraft,
  openFilterDialog,
  closeFilterDialog,
  resetFilterDraft,
  applyFilter
}: PicturesSectionProps) => {
  const quickTag = useQuickCreateTag(onTagsChange, onNavigate)
  const { openMenu } = useContextMenu()
  const [expandingId, setExpandingId] = useState<number | null>(null)
  const closeTimer = useRef<number | undefined>(undefined)
  const detailMotion = useRef<Animation | null>(null)
  const overlayRef = useRef<HTMLDivElement>(null)
  const origin = useRef<{ id: number; rect: DOMRect; src: string; aspect: number } | null>(null)
  const openPictureDetail = (item: ItemSummary, card: Element) => {
    const thumbnail = card.querySelector<HTMLImageElement>('.home__preview--loaded')
    origin.current = thumbnail?.naturalWidth && !window.matchMedia('(prefers-reduced-motion: reduce)').matches
      ? { id: item.id, rect: thumbnail.getBoundingClientRect(), src: thumbnail.currentSrc, aspect: thumbnail.naturalWidth / thumbnail.naturalHeight }
      : null
    onNavigate(`/pictures/${item.id}`)
  }

  useLayoutEffect(() => {
    const source = origin.current
    if (source?.id !== selectedItemId) {
      origin.current = null
      return
    }
    const overlay = overlayRef.current
    const viewport = overlay?.querySelector('.image-viewer__viewport')?.getBoundingClientRect()
    if (!source || !overlay?.animate || !viewport?.width || !viewport.height) return
    const bounds = overlay.getBoundingClientRect()
    const width = Math.min(viewport.width, viewport.height * source.aspect)
    const height = width / source.aspect
    const left = viewport.left - bounds.left + (viewport.width - width) / 2
    const top = viewport.top - bounds.top + (viewport.height - height) / 2
    const sx = source.rect.width / width
    const sy = source.rect.height / height
    if (!sx || !sy) return
    const dx = source.rect.left - bounds.left - left * sx
    const dy = source.rect.top - bounds.top - top * sy
    // Start with just the fitted media visible, at the list thumbnail's position.
    const animation = overlay.animate([
      {
        transform: `translate(${dx}px, ${dy}px) scale(${sx}, ${sy})`,
        clipPath: `inset(${top}px ${bounds.width - left - width}px ${bounds.height - top - height}px ${left}px round ${7 / sx}px / ${7 / sy}px)`
      },
      { transform: 'none', clipPath: 'inset(0 round 0px)' }
    ], { duration: 260, easing: 'cubic-bezier(.2,.75,.25,1)', fill: 'backwards' })
    detailMotion.current = animation
    setExpandingId(selectedItemId)
    animation.onfinish = () => setExpandingId(null)
    return () => {
      window.clearTimeout(closeTimer.current)
      detailMotion.current = null
      animation.onfinish = null
      animation.cancel()
      setExpandingId(null)
    }
  }, [selectedItemId])

  const [editingGroupedTags, setEditingGroupedTags] = useState(false)
  const selectedListItemIdSet = new Set(selectedListItemIds)

  const applyDateRangePreset = (days: number) => {
    const endDate = new Date()
    const startDate = new Date()
    startDate.setDate(startDate.getDate() - days + 1)
    setFilterStartTime(formatDateOnly(startDate))
    setFilterEndTime(formatDateOnly(endDate))
  }

  const copyItems = (items: ItemSummary[], variant: 'original' | 'snapshot') => {
    const path = variant === 'original' ? 'download' : 'snapshot'
    void copyImagesToClipboard(items.map((item) => `/api/item/${path}/${item.id}`), {
      onUnauthorized: () => onNavigate('/login')
    })
  }
  const getCopyImageActions = (items: ItemSummary[]): ContextMenuItem[] => {
    const countLabel = items.length > 1 ? `（${items.length} 张）` : ''
    return [
      {
        key: `copy-original-${items.map((item) => item.id).join('-')}`,
        label: `复制原图${countLabel}`,
        icon: <MenuCopyIcon />,
        presentation: 'quick',
        onClick: () => copyItems(items, 'original')
      },
      {
        key: `copy-snapshot-${items.map((item) => item.id).join('-')}`,
        label: `复制缩略图${countLabel}`,
        icon: <MenuCopyIcon />,
        onClick: () => copyItems(items, 'snapshot')
      }
    ]
  }
  const renderDiffCoverBadge = (isCompact: boolean) => (
    <div className={`home__preview-badge home__preview-badge--diff ${isCompact ? 'is-compact' : ''}`}>
      <span className="home__preview-badge-ring" aria-hidden="true">
        <span className="home__preview-badge-ring-inner" />
      </span>
      <span className="home__preview-badge-label">差分组</span>
    </div>
  )
  const getDiffGroupAction = (item: ItemSummary, targetItems: ItemSummary[]) => {
    const action = getDiffGroupActionState(item, selectedListItems, canCreateDiffGroup)

    return {
      label: action.kind === 'merge' ? '合并差分组' : action.kind === 'assign' ? '移入差分组' : '创建差分组',
      disabled: action.disabled,
      onClick: action.kind === 'assign'
        ? () => {
            void assignItemsToDiffGroup(action.coverId!, action.targetIds)
          }
        : () => openCreateDiffGroupDialog(targetItems)
    }
  }
  const similarAction = (item: ItemSummary): ContextMenuItem[] => canFindSimilar(item) ? [{
    key: 'similar', label: '查找相似图片', icon: <MenuDetailIcon />,
    onClick: () => onNavigate(`/similar/${item.id}`)
  }] : []
  const openDiffThumbMenu = (event: ReactMouseEvent, item: ItemSummary) => {
    if (!selectedItem?.diff_items?.length) return
    const currentCoverId = selectedItem.diff_cover_id ?? selectedItem.id
    const isCurrentCover = item.id === currentCoverId
    openMenu(event, {
      data: item,
      items: [
        {
          key: `diff-download-${item.id}`,
          label: '下载图片',
          icon: <MenuDownloadIcon />,
          onClick: () => {
            void downloadFile(`/api/item/download/${item.id}`, {
              filename: item.name,
              onUnauthorized: () => onNavigate('/login')
            })
          }
        },
        ...(canReorderDiffGroup && !isCurrentCover ? [
          {
            key: 'diff-move-up',
            label: '上移一位',
            disabled: selectedItem.diff_items.findIndex((member) => member.id === item.id) <= 1,
            onClick: () => { void moveDiffMember(item.id, -1) }
          },
          {
            key: 'diff-move-down',
            label: '下移一位',
            disabled: selectedItem.diff_items[selectedItem.diff_items.length - 1]?.id === item.id,
            onClick: () => { void moveDiffMember(item.id, 1) }
          }
        ] : []),
        {
          key: `diff-cover-${item.id}`,
          label: '设置为首图',
          icon: <MenuCoverIcon />,
          disabled: isCurrentCover,
          onClick: () => {
            void changeDiffGroupCover(currentCoverId, item.id)
          }
        },
        {
          key: `diff-remove-${item.id}`,
          label: '移除差分组',
          icon: <MenuRemoveIcon />,
          danger: true,
          disabled: isCurrentCover,
          onClick: () => {
            void removeFromDiffGroup(item.id)
          }
        },
        ...(isCurrentCover
          ? [
              {
                key: `diff-dissolve-${item.id}`,
                label: '解散差分组',
                icon: <MenuRemoveIcon />,
                danger: true,
                onClick: () => {
                  void dissolveDiffGroup(item.id)
                }
              }
            ]
          : [])
      ]
    })
  }
  const getDissolveDiffGroupAction = (item: ItemSummary) => {
    const nextSelectedListItemIds = selectedListItemIdSet.has(item.id) ? selectedListItemIds : [item.id]
    const isSingleSelected = nextSelectedListItemIds.length === 1
    const canDissolve = isSingleSelected && isDiffCoverItem(item)

    return {
      visible: canDissolve,
      label: '解散差分组',
      icon: <MenuRemoveIcon />,
      danger: true,
      onClick: () => {
        void dissolveDiffGroup(item.id)
      }
    }
  }
  const openPictureMenu = (event: ReactMouseEvent, item: ItemSummary) => {
    const card = event.currentTarget
    const contextMenuItems = snapshotDiffGroupItems(selectedListItemIdSet.has(item.id) ? selectedListItems : [item])
    if (!selectedListItemIdSet.has(item.id)) {
      handleListItemSelection(item.id)
    }

    console.info('diff_group_create_menu_open', {
      clicked_item_id: item.id,
      selected_item_ids: selectedListItemIds,
      target_item_ids: contextMenuItems.map((entry) => entry.id)
    })
    const diffGroupAction = getDiffGroupAction(item, contextMenuItems)
    const batchAddItemTagAction = getPictureTagContextMenuAction({
      item,
      selectedListItemIds,
      selectedListItemIdSet,
      canBatchAddItemTag,
      openAddItemTagDialog: (ids) => {
        setEditingGroupedTags(contextMenuItems.some((entry) => entry.diff_cover_id != null))
        openAddItemTagDialog(ids)
      }
    })
    const dissolveDiffGroupAction = getDissolveDiffGroupAction(item)
    const deleteActionState = getListItemDeleteActionState(item)
    const menuItems: ContextMenuItem[] = [
      {
        key: `download-${item.id}`,
        label: '下载',
        icon: <MenuDownloadIcon />,
        presentation: 'quick',
        onClick: () => {
          void downloadFile(`/api/item/download/${item.id}`, {
            filename: item.name,
            onUnauthorized: () => onNavigate('/login')
          })
        }
      },
      ...getCopyImageActions(contextMenuItems),
      ...similarAction(item),
      {
        key: `detail-${item.id}`,
        label: '查看详情',
        icon: <MenuDetailIcon />,
        onClick: () => openPictureDetail(item, card)
      },
      {
        key: `diff-group-${item.id}`,
        label: diffGroupAction.label,
        icon: <DiffGroupIcon />,
        disabled: diffGroupAction.disabled,
        onClick: diffGroupAction.onClick
      },
      ...(mergePictures.allowed ? [{
        key: `merge-images-${item.id}`,
        label: '合并图片',
        icon: <MenuMergeIcon />,
        danger: true,
        disabled: contextMenuItems.length < 2,
        onClick: () => mergePictures.open(contextMenuItems, item.id)
      }] : []),
      ...(batchAddItemTagAction ? [batchAddItemTagAction] : []),
      ...(dissolveDiffGroupAction.visible
        ? [
            {
              key: `diff-dissolve-${item.id}`,
              label: dissolveDiffGroupAction.label,
              icon: dissolveDiffGroupAction.icon,
              danger: dissolveDiffGroupAction.danger,
              onClick: dissolveDiffGroupAction.onClick
            }
          ]
        : []),
      ...(deleteActionState.visible
        ? [
            { key: `delete-separator-${item.id}`, type: 'separator' as const },
            {
              key: `delete-${item.id}`,
              label: '移入回收站',
              icon: <MenuRemoveIcon />,
              danger: true,
              disabled: deleteActionState.disabled,
              onClick: () => openDeleteItemDialog(item)
            }
          ]
        : [])
    ]

    openMenu(event, { data: item, items: menuItems })
  }
  const returnToList = () => {
    const historyState = window.history.state as { picfolioReturnTo?: string } | null
    if (historyState?.picfolioReturnTo) {
      window.history.back()
      return
    }
    onNavigate('/pictures')
  }

  const closeDetail = () => {
    const motion = detailMotion.current
    if (!motion || window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      returnToList()
      return
    }
    if (motion.playbackRate < 0) return
    // Reuse the exact thumbnail crop and resume from the current frame on a quick close.
    // Safari can suspend animation frames while the page is obscured.
    const finishClose = () => {
      window.clearTimeout(closeTimer.current)
      motion.onfinish = null
      returnToList()
    }
    closeTimer.current = window.setTimeout(finishClose, 450)
    motion.onfinish = finishClose
    motion.playbackRate = -1.3
    motion.play()
  }

  useEffect(() => {
    if (selectedItemId === null) return

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      if (
        mergePictures.items.length > 0 ||
        isDeleteItemDialogOpen ||
        isAddItemTagDialogOpen ||
        isCreateItemTagDialogOpen ||
        isTagDefinitionEditOpen ||
        isSourceUrlDialogOpen
      ) {
        return
      }
      closeDetail()
    }

    window.addEventListener('keydown', handleKeyDown)
    return () => window.removeEventListener('keydown', handleKeyDown)
  }, [
    closeDetail,
    mergePictures.items.length,
    isAddItemTagDialogOpen,
    isCreateItemTagDialogOpen,
    isTagDefinitionEditOpen,
    isDeleteItemDialogOpen,
    isSourceUrlDialogOpen,
    selectedItemId
  ])

  return (
    <>
      <div className="home__content" ref={contentRef}>
        <div className="home__top-bar">
          {selectedItemId !== null ? (
            <div className="home__viewer-toolbar">
              <button type="button" className="home__menu-toggle" onClick={onToggleNavDrawer} aria-label="打开页面导航">
                <span className="home__menu-toggle-icon" aria-hidden="true">☰</span>
              </button>
              <Button variant="neutral" onClick={closeDetail}>返回</Button>
              <strong title={selectedItem?.name}>{selectedItem?.name || `#${selectedItemId}`}</strong>
              <Button variant="neutral" aria-expanded={isDetailPanelOpen} onClick={() => setIsDetailPanelOpen(prev => !prev)}>
                {isDetailPanelOpen ? '收起详情' : '展开详情'}
              </Button>
              <Button variant="neutral" aria-haspopup="menu" onClick={event => openMenu(event, {
                anchorToTarget: true,
                items: [
                  { key: 'refresh', label: '刷新详情', disabled: isLoadingSelectedItem || isEditingName,
                    onClick: () => { void refreshSelectedItem(); void fetchItemTags(selectedItemId) } },
                  ...(selectedItem ? [
                    { key: 'copy', label: '复制原图', icon: <MenuCopyIcon />, onClick: () => copyItems([selectedItem], 'original') },
                    { key: 'download', label: '下载图片', icon: <MenuDownloadIcon />, onClick: () => {
                      void downloadFile(`/api/item/download/${selectedItem.id}`, {
                        filename: selectedItem.name, onUnauthorized: () => onNavigate('/login')
                      })
                    } },
                    ...similarAction(selectedItem)
                  ] : []),
                  ...(canDeleteItem && selectedItem ? [{ key: 'trash', label: '移入回收站', danger: true,
                    icon: <MenuRemoveIcon />, onClick: () => openDeleteItemDialog(selectedItem) }] : [])
                ]
              })}>更多</Button>
            </div>
          ) : (
            <>
              <PicturesToolbar
                filters={filters}
                setFilters={setFilters}
                tagNameMap={tagNameMap}
                orderOptions={orderOptions}
                itemListWidth={itemListWidth}
                itemListWidthMin={itemListWidthMin}
                itemListWidthMax={itemListWidthMax}
                displayMode={displayMode}
                setItemListWidth={setItemListWidth}
                setDisplayMode={setDisplayMode}
                canUploadImage={canUploadImage}
                isUploadingImage={isUploadingImage}
                uploadInputRef={uploadInputRef}
                handleUploadImage={handleUploadImage}
                triggerUploadPicker={triggerUploadPicker}
                isLoadingItems={isLoadingItems}
                loadItems={loadItems}
                openFilterDialog={openFilterDialog}
                onToggleNavDrawer={onToggleNavDrawer}
              />
            </>
          )}
        </div>

        <section className="home__panel home__panel--pictures">
          {isLoadingItems && imageItems.length === 0 ? <Loading variant="skeleton" message="正在加载图片" /> : null}
          {itemsError ? <p className="home__error">{itemsError}</p> : null}
          {!itemsError && imageItems.length === 0 && !isLoadingItems ? <EmptyState kind="pictures" message="没有找到图片" className="home__pictures-empty" /> : null}

          {imageItems.length > 0 ? (
            <div className="home__masonry" ref={masonryRef}>
              {displayMode === 'masonry' ? (
                <div className="home__masonry-inner">
                  {masonryColumnItems.map((columnItems, columnIndex) => (
                    <div className="home__column" key={`column-${columnIndex}`} style={{ width: renderColumnWidth }}>
                      {columnItems.map((item) => (
                        <PictureCard
                          key={item.id}
                          className={`home__card home__card--clickable ${selectedListItemIdSet.has(item.id) ? 'home__card--active' : ''}`}
                          onClick={(event) => {
                            handleListItemSelection(item.id, {
                              shiftKey: event.shiftKey,
                              metaKey: event.metaKey,
                              ctrlKey: event.ctrlKey
                            })
                          }}
                          onDoubleClick={(event) => openPictureDetail(item, event.currentTarget)}
                          onContextMenu={(event) => openPictureMenu(event, item)}
                          onKeyDown={(event) => {
                            if (event.key === 'Enter' || event.key === ' ') {
                              event.preventDefault()
                              handleListItemSelection(item.id, {
                                shiftKey: event.shiftKey,
                                metaKey: event.metaKey,
                                ctrlKey: event.ctrlKey
                              })
                            }
                          }}
                        >
                          <PicturePreview
                            item={item}
                            className="home__preview-wrap"
                            style={{ paddingTop: `${item.width > 0 ? (item.height / item.width) * 100 : 100}%` }}
                            loaded={Boolean(loadedImageIds[item.id])}
                            failed={Boolean(failedImageIds[item.id])}
                            imageRef={handleImageRef(item.id)}
                            onLoad={() => markImageLoaded(item.id)}
                            onError={() => markImageFailed(item.id)}
                            badge={isDiffCoverItem(item) ? renderDiffCoverBadge(renderColumnWidth < 180) : null}
                          />
                        </PictureCard>
                      ))}
                    </div>
                  ))}
                </div>
              ) : (
                <div className="home__rows">
                  {rowLayouts.map((row, rowIndex) => (
                    <div key={`row-${rowIndex}`} className="home__row" style={{ height: row.height }}>
                      {row.items.map(({ item, width, height }) => (
                        <PictureCard
                          key={item.id}
                          className={`home__row-card home__card home__card--clickable ${selectedListItemIdSet.has(item.id) ? 'home__card--active' : ''}`}
                          style={{ width, height }}
                          onClick={(event) => {
                            handleListItemSelection(item.id, {
                              shiftKey: event.shiftKey,
                              metaKey: event.metaKey,
                              ctrlKey: event.ctrlKey
                            })
                          }}
                          onDoubleClick={(event) => openPictureDetail(item, event.currentTarget)}
                          onContextMenu={(event) => openPictureMenu(event, item)}
                          onKeyDown={(event) => {
                            if (event.key === 'Enter' || event.key === ' ') {
                              event.preventDefault()
                              handleListItemSelection(item.id, {
                                shiftKey: event.shiftKey,
                                metaKey: event.metaKey,
                                ctrlKey: event.ctrlKey
                              })
                            }
                          }}
                        >
                          <PicturePreview
                            item={item}
                            className="home__row-preview-wrap"
                            loaded={Boolean(loadedImageIds[item.id])}
                            failed={Boolean(failedImageIds[item.id])}
                            imageRef={handleImageRef(item.id)}
                            onLoad={() => markImageLoaded(item.id)}
                            onError={() => markImageFailed(item.id)}
                            badge={isDiffCoverItem(item) ? renderDiffCoverBadge(width < 180) : null}
                          />
                        </PictureCard>
                      ))}
                    </div>
                  ))}
                </div>
              )}
              {isLoadingMore ? <Loading variant="inline" message="正在加载更多图片" /> : null}
              {!hasMoreItems && imageItems.length > 0 ? <p className="home__load-more">已显示全部图片</p> : null}
            </div>
          ) : null}

          {selectedItemId !== null ? (
            <div className="home__detail-overlay" ref={overlayRef}>
              <div
                className="home__detail-overlay-backdrop"
                aria-hidden="true"
                onClick={closeDetail}
              />
              <div className={`home__detail home__detail--overlay ${isDetailPanelOpen ? '' : 'home__detail--collapsed'}`}>
                <PictureDetailMedia
                  holdPreview={expandingId === selectedItemId}
                  previewSrc={origin.current?.id === selectedItemId ? origin.current.src : undefined}
                  src={selectedItemPreviewSrc}
                  alt={selectedItem?.name ?? `Item ${selectedItemId}`}
                  diffItems={selectedItem?.diff_items}
                  currentItemId={selectedItemId}
                  awaitingDetail={!selectedItem && !selectedItemError}
                  onNavigate={onNavigate}
                  onDiffContextMenu={openDiffThumbMenu}
                  onContextMenu={(event) => {
                    if (!selectedItem) return
                    openMenu(event, {
                      data: selectedItem,
                      items: [
                        ...similarAction(selectedItem),
                        {
                          key: `detail-copy-original-${selectedItem.id}`,
                          label: '复制原图',
                          icon: <MenuCopyIcon />,
                          onClick: () => copyItems([selectedItem], 'original')
                        }
                      ]
                    })
                  }}
                />
                <div className="home__detail-info">
                  {selectedItem ? (
                    <div className="home__detail-stack">
                      <PictureDetailHero
                        item={selectedItem}
                        canEdit={canEditItemName}
                        editing={isEditingName}
                        nameDraft={nameDraft}
                        nameError={nameError}
                        saving={isSavingName}
                        onNameChange={setNameDraft}
                        onStartEdit={startEditName}
                        onCancelEdit={cancelEditName}
                        onSave={() => void saveItemName()}
                      />

                      <PictureDetailTags
                        canAdd={canAddItemTag}
                        tags={itemTags}
                        loading={isLoadingItemTags}
                        error={itemTagsError}
                        deletingTagIds={deletingItemTagIds}
                        onAdd={() => {
                          setEditingGroupedTags(selectedItem.diff_cover_id != null)
                          openAddItemTagDialog([selectedItem.id])
                        }}
                        onFilter={filterByDetailTag}
                        canManageTags={canManageDetailTags}
                        onEdit={onEditDetailTag}
                        onRemove={(tagId) => {
                          if (selectedItemId !== null) void deleteItemTag(selectedItemId, tagId)
                        }}
                      />

                      <PictureDetailSources item={selectedItem} canEdit={canUpdateSourceUrl} onEdit={startEditSourceUrl} />
                      <PictureDetailMetadata item={selectedItem} />
                    </div>
                  ) : (
                    <>
                      {isLoadingSelectedItem ? (
                        <Loading variant="centered" message="正在加载图片详情" />
                      ) : selectedItemError ? (
                        <p className="home__error">{selectedItemError}</p>
                      ) : (
                        <EmptyState kind="pictures" compact message="暂无图片详情" />
                      )}
                    </>
                  )}
                </div>
              </div>
            </div>
          ) : null}
        </section>
      </div>

      <MergePicturesDialog merge={mergePictures} />
      <CreateDiffGroupDialog
        open={isCreateDiffGroupDialogOpen}
        items={createDiffGroupItems}
        coverId={createDiffGroupCoverId}
        setCoverId={setCreateDiffGroupCoverId}
        selectedCoverItem={selectedDiffGroupCoverItem}
        creating={isCreatingDiffGroup}
        error={createDiffGroupError}
        icon={<DiffGroupIcon />}
        onClose={closeCreateDiffGroupDialog}
        onCreate={() => void createDiffGroup()}
      />
      <DeletePictureDialog
        open={isDeleteItemDialogOpen}
        item={deleteItemTarget}
        deleting={isDeletingItem}
        onClose={closeDeleteItemDialog}
        onConfirm={() => void handleDeleteItem()}
      />
      <Dialog
        open={isAddItemTagDialogOpen}
        title="编辑标签"
        description={addItemTagTargetIds.length > 1 ? `编辑 ${addItemTagTargetIds.length} 张图片的共有标签，个别图片独有的标签会保留。` : '选择该图片要保留的标签。'}
        onClose={() => !quickTag.creating && closeAddItemTagDialog()}
        closeOnOverlay={!isAddingItemTags && !quickTag.creating}
        closeOnEsc={!isAddingItemTags && !quickTag.creating}
        footer={(
          <div className="home__detail-add-tag-footer">
            <Button variant="neutral" status={!tagUpdate || !canCreateTags || isAddingItemTags || isCreatingItemTag || quickTag.creating ? 'disabled' : 'normal'} onClick={openCreateItemTagDialog}>
              新建标签
            </Button>
            <div className="home__detail-add-tag-actions">
              <Button variant="neutral" status={isAddingItemTags || quickTag.creating ? 'disabled' : 'normal'} onClick={closeAddItemTagDialog}>
                取消
              </Button>
              <Button variant="primary" status={isAddingItemTags ? 'loading' : !tagUpdate || !(tagUpdate.added || tagUpdate.removed) || quickTag.creating ? 'disabled' : 'normal'} onClick={() => void handleAddItemTags()}>
                保存
              </Button>
            </div>
          </div>
        )}
      >
        <div
          className="home__detail-add-tag"
          onKeyDownCapture={(event) => {
            if (event.key !== 'Enter') return
            const target = event.target
            if (!(target instanceof Element)) return
            if (target.closest('.select-field__panel')) return
            if (target.closest('button, textarea, [role="button"]')) return
            event.preventDefault()
            event.stopPropagation()
            if (!quickTag.creating) void handleAddItemTags()
          }}
        >
          <div className="home__detail-add-tag-summary">
            <span className="home__detail-add-tag-summary-label">操作对象</span>
            <span className="home__detail-add-tag-summary-value">
              {addItemTagTargetIds.length > 1
                ? `已选 ${addItemTagTargetIds.length} 张图片`
                : '当前图片'}
            </span>
          </div>
          <SelectField
            onCreate={canCreateTags ? quickTag.create : undefined}
            options={tagOptions}
            value={addItemTagIds}
            mode="multiple"
            onChange={(next: SelectFieldValue) => {
              const value = Array.isArray(next) ? next : next ? [next] : []
              setAddItemTagIds(value)
            }}
            disabled={!tagUpdate || isLoadingTags || isLoadingBatchItemTags || isAddingItemTags || quickTag.creating}
            placeholder={isLoadingBatchItemTags ? '正在读取图片标签…' : isLoadingTags ? 'Loading tags...' : 'Tags'}
            searchPlaceholder="搜索标签"
          />
          {tagUpdate && <p role="status">新增 {tagUpdate.added} 个 · 移除 {tagUpdate.removed} 个。{editingGroupedTags && '变更将同步到同组图片。'}</p>}
          {addItemTagError ? <p className="home__error">{addItemTagError}</p> : null}
        </div>
      </Dialog>
      <Dialog
        open={isCreateItemTagDialogOpen}
        title="新建标签"
        description="创建新标签并选择父级。"
        onClose={closeCreateItemTagDialog}
        closeOnOverlay={!isCreatingItemTag}
        closeOnEsc={!isCreatingItemTag}
        actions={[
          {
            key: 'cancel',
            label: '取消',
            variant: 'neutral',
            status: isCreatingItemTag ? 'disabled' : 'normal',
            onClick: closeCreateItemTagDialog
          },
          {
            key: 'confirm',
            label: '新建',
            variant: 'primary',
            status: isCreatingItemTag ? 'loading' : 'normal',
            onClick: () => void handleCreateTagFromPictures()
          }
        ]}
      >
        <div className="home__tag-form">
          <InputField
            value={createItemTagName}
            onChange={(event) => setCreateItemTagName(event.target.value)}
            placeholder="输入标签名称"
            leftText="名称"
            status={isCreatingItemTag ? 'disabled' : 'normal'}
          />
          <SelectField
            options={parentSelectOptions}
            value={createItemTagParentId === null ? 'root' : String(createItemTagParentId)}
            mode="single"
            leftText="父标签"
            disabled={isCreatingItemTag}
            onChange={(next: SelectFieldValue) => {
              const value = Array.isArray(next) ? (next[0] ?? 'root') : (next || 'root')
              setCreateItemTagParentId(value === 'root' ? null : Number(value))
            }}
            placeholder="选择父级标签"
            searchPlaceholder="搜索父级标签"
          />
          <TagAliasEditor name={createItemTagName} onNameChange={setCreateItemTagName} value={createItemTagAliases} onChange={setCreateItemTagAliases} disabled={isCreatingItemTag} />
        </div>
      </Dialog>
      <PictureSourceDialog
        open={isSourceUrlDialogOpen}
        saving={isSavingSourceUrl}
        drafts={sourceUrlDrafts}
        input={sourceUrlInput}
        error={sourceUrlError}
        onClose={cancelEditSourceUrl}
        onInputChange={setSourceUrlInput}
        onAdd={addSourceUrlDraft}
        onRemove={removeSourceUrlDraft}
        onSave={() => void saveSourceUrl()}
      />
      <Dialog
        open={isFilterDialogOpen}
        title="筛选条件"
        description="按标签或创建日期缩小当前列表。多个标签会匹配任一标签。"
        onClose={closeFilterDialog}
        actions={[
          { key: 'reset', label: '重置', variant: 'neutral', onClick: resetFilterDraft },
          { key: 'cancel', label: '取消', variant: 'neutral', onClick: closeFilterDialog },
          { key: 'confirm', label: '应用', variant: 'primary', onClick: applyFilter }
        ]}
      >
        <div className="home__filter-dialog">
          <div className="home__filter-dialog-field">
            <div className="home__filter-dialog-label-row">
              <label className="home__filter-dialog-label">标签</label>
              {filterTagIds.length > 0 ? <span className="home__filter-dialog-count">已选 {filterTagIds.length}</span> : null}
            </div>
            <SelectField
              options={tagOptions}
              value={filterTagIds}
              mode="multiple"
              onChange={(next: SelectFieldValue) => {
                const value = Array.isArray(next) ? next : next ? [next] : []
                setFilterTagIds(value)
              }}
              disabled={isLoadingTags}
              placeholder={isLoadingTags ? '正在加载标签...' : '搜索或选择标签'}
              searchPlaceholder="搜索标签"
            />
            <p className="home__filter-dialog-hint">可选择多个标签，匹配任一标签即可。</p>
          </div>
          <div className="home__filter-dialog-field home__filter-dialog-field--condition">
            <label className="home__filter-dialog-label">创建日期</label>
            <div className="home__filter-dialog-date-range">
              <TimePicker mode="date" value={filterStartTime} onChange={setFilterStartTime} placeholder="起始日期" rightText="选择" />
              <span className="home__filter-dialog-date-separator" aria-hidden="true">至</span>
              <TimePicker mode="date" value={filterEndTime} onChange={setFilterEndTime} placeholder="结束日期" rightText="选择" />
            </div>
            <div className="home__filter-dialog-presets" aria-label="日期快捷筛选">
              <Button variant="neutral" onClick={() => applyDateRangePreset(1)}>今天</Button>
              <Button variant="neutral" onClick={() => applyDateRangePreset(7)}>最近 7 天</Button>
              <Button variant="neutral" onClick={() => applyDateRangePreset(30)}>最近 30 天</Button>
            </div>
          </div>
          {filterError ? <p className="home__error">{filterError}</p> : null}
        </div>
      </Dialog>
    </>
  )
}

export default PicturesSection
