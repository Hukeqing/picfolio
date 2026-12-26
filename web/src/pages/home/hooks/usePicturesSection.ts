import { useMergePictures } from './useMergePictures'
import { createdTagId } from '../tagAliasSuggestions'
import type { TagMatch } from '../tagAliasSuggestions'
import { useCallback, useEffect, useMemo, useRef, useState, type SetStateAction } from 'react'
import type { SelectFieldOption } from '../../../component/select-field'
import request from '../../../utils/request'
import toast from '../../../utils/toast'
import type { CurrentUser } from '../../../App'
import type { ItemDetail, ItemFilters, ItemSummary, ItemTag } from '../types'
import { usePicturesSelection } from './usePicturesSelection'
import { usePicturesLayout, type RowLayout } from './usePicturesLayout'
import { useItemTagDialog } from './useItemTagDialog'
import { usePictureImageState } from './usePictureImageState'
import { usePictureUpload } from './usePictureUpload'
import { usePicturesFilters } from './usePicturesFilters'
import {
  MASONRY_MAX_WIDTH,
  PAGE_SIZE,
  areFiltersEqual,
  buildFilterSearch,
  compareItemsByCreatedAt,
  withDiffCoverFirst,
  moveDiffMemberOnePlace,
  dedupeItemsById,
  defaultFilters,
  getMasonryMetrics,
  getFinalTagIdsAfterRemoval,
  getDefaultDiffGroupCoverId,
  snapshotDiffGroupItems,
  getItemDetailMediaUrl,
  isDiffCoverItem,
  isImageItem,
  mergeSourceUrls,
  normalizeSourceUrls,
  parseFiltersFromSearch,
  replacePictureTagFilter,
  parseSourceUrlInput,
  pathToPictureId,
  selectDiffGroupReplacementItem,
  toDayBoundaryUnixSeconds
} from '../utils'

const ITEM_LIST_WIDTH_MIN = 80
const ITEM_LIST_WIDTH_MAX = 480
const DEFAULT_ROW_HEIGHT = 220
const newDiffGroupTraceId = () => window.crypto?.randomUUID?.() ??
  `dg-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`

export type PicturesDisplayMode = 'masonry' | 'rows'

type UsePicturesSectionParams = {
  activeKey: string
  pathname: string
  currentUser: CurrentUser | null | undefined
  onNavigate: (path: string, options?: { replace?: boolean }) => void
  tagOptions: SelectFieldOption[]
}

export const usePicturesSection = ({
  activeKey,
  pathname,
  currentUser,
  onNavigate,
  tagOptions
}: UsePicturesSectionParams) => {
  const [search, setSearch] = useState(() => window.location.search)
  const [items, setItems] = useState<ItemSummary[]>([])
  const [isLoadingItems, setIsLoadingItems] = useState(false)
  const [itemsError, setItemsError] = useState('')
  const [filters, setFiltersState] = useState<ItemFilters>(defaultFilters)
  const lastSyncedSearchRef = useRef<string>('')
  const setFilters = useCallback((value: SetStateAction<ItemFilters>) => {
    const nextFilters = typeof value === 'function'
      ? (value as (previous: ItemFilters) => ItemFilters)(filters)
      : value
    setFiltersState(nextFilters)

    if (activeKey !== 'pictures') return
    const nextSearch = buildFilterSearch(nextFilters)
    if (nextSearch !== window.location.search) {
      window.history.replaceState({}, '', `${pathname}${nextSearch}`)
    }
    lastSyncedSearchRef.current = nextSearch
    setSearch(nextSearch)
  }, [activeKey, filters, pathname])
  const filterByDetailTag = useCallback((tagId: number) => {
    const nextFilters = replacePictureTagFilter(parseFiltersFromSearch(window.location.search), [String(tagId)])
    const nextSearch = buildFilterSearch(nextFilters)
    setFiltersState(nextFilters)
    lastSyncedSearchRef.current = nextSearch
    setSearch(nextSearch)
    onNavigate(`/pictures${nextSearch}`)
  }, [onNavigate])
  const [currentPage, setCurrentPage] = useState(1)
  const [hasMoreItems, setHasMoreItems] = useState(true)
  const [isLoadingMore, setIsLoadingMore] = useState(false)
  const [itemTags, setItemTags] = useState<ItemTag[]>([])
  const [isLoadingItemTags, setIsLoadingItemTags] = useState(false)
  const [itemTagsError, setItemTagsError] = useState('')
  const [deletingItemTagIds, setDeletingItemTagIds] = useState<Record<number, boolean>>({})
  const [isCreateItemTagDialogOpen, setIsCreateItemTagDialogOpen] = useState(false)
  const [createItemTagName, setCreateItemTagName] = useState('')
  const [createItemTagAliases, setCreateItemTagAliases] = useState<string[]>([])
  const [createItemTagParentId, setCreateItemTagParentId] = useState<number | null>(null)
  const [isCreatingItemTag, setIsCreatingItemTag] = useState(false)
  const [isLoadingSelectedItem, setIsLoadingSelectedItem] = useState(false)
  const [selectedItemError, setSelectedItemError] = useState('')
  const [isDetailPanelOpen, setIsDetailPanelOpen] = useState(true)
  const [isEditingName, setIsEditingName] = useState(false)
  const [nameDraft, setNameDraft] = useState('')
  const [nameError, setNameError] = useState('')
  const [isSavingName, setIsSavingName] = useState(false)
  const [isSourceUrlDialogOpen, setIsSourceUrlDialogOpen] = useState(false)
  const [sourceUrlDrafts, setSourceUrlDrafts] = useState<string[]>([])
  const [sourceUrlInput, setSourceUrlInput] = useState('')
  const [sourceUrlError, setSourceUrlError] = useState('')
  const [isSavingSourceUrl, setIsSavingSourceUrl] = useState(false)
  const [isDeleteItemDialogOpen, setIsDeleteItemDialogOpen] = useState(false)
  const [deleteItemTarget, setDeleteItemTarget] = useState<ItemSummary | null>(null)
  const [isDeletingItem, setIsDeletingItem] = useState(false)
  const [isCreateDiffGroupDialogOpen, setIsCreateDiffGroupDialogOpen] = useState(false)
  const [createDiffGroupItems, setCreateDiffGroupItems] = useState<ItemSummary[]>([])
  const [createDiffGroupCoverId, setCreateDiffGroupCoverId] = useState<string>('')
  const [createDiffGroupError, setCreateDiffGroupError] = useState('')
  const [isCreatingDiffGroup, setIsCreatingDiffGroup] = useState(false)
  const [masonryColumns, setMasonryColumns] = useState(1)
  const [masonryColumnWidth, setMasonryColumnWidth] = useState(MASONRY_MAX_WIDTH)
  const [itemListWidth, setItemListWidth] = useState(MASONRY_MAX_WIDTH)
  const [displayMode, setDisplayMode] = useState<PicturesDisplayMode>('masonry')
  const [listContainerWidth, setListContainerWidth] = useState(0)
  const [itemCache, setItemCache] = useState<Record<number, ItemSummary>>({})
  const masonryRef = useRef<HTMLDivElement | null>(null)
  const contentRef = useRef<HTMLDivElement | null>(null)
  const uploadInputRef = useRef<HTMLInputElement>(null)
  const lastAutoFillKeyRef = useRef('')
  const lastListUrlRef = useRef('')
  const lastListLoadSignatureRef = useRef('')
  const lastSelectedItemFetchIdRef = useRef<number | null>(null)
  const createDiffGroupDialogTraceRef = useRef<{ dialogId: string; openedItemIds: number[] } | null>(null)
  const appendInFlightRef = useRef(false)
  const loadRequestIdRef = useRef(0)

  const {
    isFilterDialogOpen,
    filterTagIds,
    setFilterTagIds,
    filterStartTime,
    setFilterStartTime,
    filterEndTime,
    setFilterEndTime,
    filterError,
    openFilterDialog,
    closeFilterDialog,
    resetFilterDraft,
    applyFilter
  } = usePicturesFilters({ filters, setFilters })
  const imageItems = items.filter((item) => isImageItem(item))
  const {
    selectedListItemIds,
    selectedListItems,
    selectedListItemIdSet,
    handleListItemSelection,
    retainSelectedItems,
    selectSingleListItem
  } = usePicturesSelection(imageItems)
  const { loadedImageIds, failedImageIds, handleImageRef, markImageLoaded, markImageFailed, resetImageState } = usePictureImageState()
  const selectedItemId = useMemo(() => pathToPictureId(pathname), [pathname])
  const selectedItem = selectedItemId !== null ? itemCache[selectedItemId] as ItemDetail | undefined : undefined
  const selectedItemPreviewSrc = useMemo(() => {
    if (selectedItemId === null) return ''
    return selectedItem ? getItemDetailMediaUrl(selectedItem) : `/api/item/detail/${selectedItemId}`
  }, [selectedItem?.file_type, selectedItemId])
  const canAddItemTag = Boolean(selectedItem?.allowed_actions?.includes('add_tag'))
  const canBatchAddItemTag = Boolean(currentUser?.allowed_actions?.includes('batch_add_tag'))
  const canEditItemName = Boolean(selectedItem?.allowed_actions?.includes('edit'))
  const canUpdateSourceUrl = Boolean(selectedItem?.allowed_actions?.includes('update_source_url'))
  const canDeleteItem = Boolean(selectedItem?.allowed_actions?.includes('delete'))
  const canUploadImage = Boolean(currentUser?.allowed_actions?.includes('upload_image'))
  const hasSelectedDiffGroupItem = selectedListItems.some((item) => item.diff_cover_id != null)
  const canCreateDiffGroup = selectedListItems.length >= 2 && !hasSelectedDiffGroupItem
  const parentSelectOptions = useMemo<SelectFieldOption[]>(
    () => [{ key: 'root', label: '无父级' }, ...tagOptions],
    [tagOptions]
  )
  const selectedDiffGroupCoverItem = useMemo(() => {
    if (!createDiffGroupCoverId) return null
    return createDiffGroupItems.find((item) => String(item.id) === createDiffGroupCoverId) ?? null
  }, [createDiffGroupCoverId, createDiffGroupItems])
  const selectGroupReplacementItem = useCallback((groupItems: ItemSummary[], excludeItemId: number) => {
    return selectDiffGroupReplacementItem(groupItems, excludeItemId)
  }, [])
  const { masonryColumnItems, renderColumnWidth, rowLayouts, rowLayoutsHeight } = usePicturesLayout({
    imageItems,
    masonryColumns,
    masonryColumnWidth,
    itemListWidth,
    listContainerWidth
  })

  const compareItemsByFilters = useCallback((left: ItemSummary, right: ItemSummary) => {
    return compareItemsByCreatedAt(left, right, filters.order)
  }, [filters.order])

  const loadItems = useCallback(async (page: number, append: boolean) => {
    if (currentUser === undefined) return
    if (currentUser === null) {
      setItems([])
      setItemsError('')
      setCurrentPage(1)
      setHasMoreItems(false)
      return
    }

    if (append && appendInFlightRef.current) return
    const requestId = ++loadRequestIdRef.current

    const params = new URLSearchParams({
      page: String(page),
      page_size: String(PAGE_SIZE),
      order: filters.order === 'asc' ? 'asc' : 'desc'
    })
    if (filters.tagIds.length > 0) params.set('tag_ids', filters.tagIds.join(','))
    const startTime = toDayBoundaryUnixSeconds(filters.startTime, 'start')
    const endTime = toDayBoundaryUnixSeconds(filters.endTime, 'end')
    if (startTime) params.set('start_time', startTime)
    if (endTime) params.set('end_time', endTime)

    if (append) {
      setIsLoadingMore(true)
      appendInFlightRef.current = true
    } else {
      setIsLoadingItems(true)
      setItemsError('')
      setItems([])
      resetImageState()
      setCurrentPage(1)
      setHasMoreItems(true)
      lastAutoFillKeyRef.current = ''
    }

    try {
      const data = await request<ItemSummary[] | { items?: ItemSummary[] }>(
        `/api/item/list?${params.toString()}`,
        {
          onUnauthorized: () => onNavigate('/login'),
          onError: (message) => setItemsError(message)
        }
      )
      if (!data) {
        if (!append) {
          setItems([])
        }
        setHasMoreItems(false)
        return
      }
      if (requestId !== loadRequestIdRef.current) return

      const rawNextItems = Array.isArray(data)
        ? data
        : data && typeof data === 'object' && 'items' in data
          ? Array.isArray((data as { items?: ItemSummary[] }).items)
            ? (data as { items?: ItemSummary[] }).items ?? []
            : []
          : []
      const nextItems = dedupeItemsById(rawNextItems).sort(compareItemsByFilters)
      setItems((prev) => {
        if (!append) return nextItems
        const merged = [...prev, ...nextItems]
        return dedupeItemsById(merged).sort(compareItemsByFilters)
      })
      // Appending cannot invalidate existing selections; only a replacement list can.
      if (!append) retainSelectedItems(new Set(nextItems.map((item) => item.id)))
      setItemCache((prev) => {
        if (nextItems.length === 0) return prev
        const nextCache = { ...prev }
        nextItems.forEach((item) => {
          nextCache[item.id] = item
        })
        return nextCache
      })
      if (!append) {
        resetImageState()
      }
      setCurrentPage(page)
      setHasMoreItems(rawNextItems.length >= PAGE_SIZE)
    } catch {
      setItemsError('Network error while loading items.')
      if (!append) {
        setItems([])
      }
      setHasMoreItems(false)
    } finally {
      if (append) {
        setIsLoadingMore(false)
        appendInFlightRef.current = false
      } else {
        setIsLoadingItems(false)
      }
    }
  }, [compareItemsByFilters, currentUser, dedupeItemsById, filters, items, onNavigate, resetImageState, retainSelectedItems])

  const refreshAfterImageMerge = useCallback(async () => {
    setItemCache({})
    retainSelectedItems(new Set())
    await loadItems(1, false)
  }, [loadItems, retainSelectedItems])
  const mergePictures = useMergePictures({
    allowed: ['ADMIN', 'MANAGER'].includes(currentUser?.role ?? ''),
    onUnauthorized: () => onNavigate('/login'),
    onMerged: refreshAfterImageMerge
  })

  const openCreateDiffGroupDialog = useCallback((targetItems: ItemSummary[]) => {
    const frozenItems = snapshotDiffGroupItems(targetItems)
    const covers = frozenItems.filter(isDiffCoverItem)
    const merging = covers.length >= 2 && frozenItems.every((item) => item.diff_cover_id == null || isDiffCoverItem(item))
    if (frozenItems.length < 2 || (!merging && frozenItems.some((item) => item.diff_cover_id != null))) return
    const dialogId = newDiffGroupTraceId()
    const openedItemIds = frozenItems.map((item) => item.id)
    createDiffGroupDialogTraceRef.current = { dialogId, openedItemIds }
    console.info(merging ? 'diff_group_merge_dialog_open' : 'diff_group_create_dialog_open', {
      dialog_id: dialogId,
      opened_item_ids: openedItemIds,
      selected_item_ids: selectedListItemIds
    })
    setCreateDiffGroupItems(frozenItems)
    const defaultCoverId = getDefaultDiffGroupCoverId(merging ? covers : frozenItems)
    setCreateDiffGroupCoverId(defaultCoverId === null ? '' : String(defaultCoverId))
    setCreateDiffGroupError('')
    setIsCreateDiffGroupDialogOpen(true)
  }, [selectedListItemIds])

  const closeCreateDiffGroupDialog = useCallback(() => {
    if (isCreatingDiffGroup) return
    setIsCreateDiffGroupDialogOpen(false)
    setCreateDiffGroupItems([])
    setCreateDiffGroupError('')
    createDiffGroupDialogTraceRef.current = null
  }, [isCreatingDiffGroup])

  const createDiffGroup = useCallback(async () => {
    if (!currentUser || isCreatingDiffGroup || !isCreateDiffGroupDialogOpen) return
    const groupCoverIds = createDiffGroupItems.filter(isDiffCoverItem).map((item) => item.id)
    const merging = groupCoverIds.length >= 2
    const traceId = newDiffGroupTraceId()
    const submittedItemIds = createDiffGroupItems.map((item) => item.id)
    console.info(merging ? 'diff_group_merge_submit' : 'diff_group_create_submit', {
      trace_id: traceId,
      dialog_id: createDiffGroupDialogTraceRef.current?.dialogId ?? null,
      opened_item_ids: createDiffGroupDialogTraceRef.current?.openedItemIds ?? null,
      selected_item_ids: selectedListItemIds,
      submitted_item_ids: submittedItemIds,
      cover_item_id: createDiffGroupCoverId
    })
    if (createDiffGroupItems.length < 2) {
      setCreateDiffGroupError('至少需要选择 2 张图片。')
      return
    }
    const coverItemId = Number(createDiffGroupCoverId)
    if (!Number.isInteger(coverItemId) || !(merging ? groupCoverIds : submittedItemIds).includes(coverItemId)) {
      setCreateDiffGroupError('请选择首图。')
      return
    }
    setIsCreatingDiffGroup(true)
    setCreateDiffGroupError('')
    try {
      const result = await request(merging ? '/api/diff-group/merge' : '/api/diff-group/create', {
        method: 'PUT',
        headers: {
          'Content-Type': 'application/json',
          'X-Picfolio-Trace-Id': traceId
        },
        body: JSON.stringify({
          cover_item_id: coverItemId,
          ...(merging ? {
            group_cover_ids: groupCoverIds,
            item_ids: createDiffGroupItems.filter((item) => item.diff_cover_id == null).map((item) => item.id)
          } : { item_ids: submittedItemIds })
        }),
        onUnauthorized: () => onNavigate('/login'),
        onError: (message) => setCreateDiffGroupError(message),
        expect: 'none'
      })
      console.info(merging ? 'diff_group_merge_response' : 'diff_group_create_response', { trace_id: traceId, success: Boolean(result) })
      if (!result) return
      toast(merging ? '差分组合并成功。' : '差分组创建成功。', { type: 'success' })
      setIsCreateDiffGroupDialogOpen(false)
      createDiffGroupDialogTraceRef.current = null
      setCreateDiffGroupItems([])
      const selectedItemIdSet = new Set(submittedItemIds)
      setItems((prev) => {
        const nextItems = prev
          .filter((item) => !selectedItemIdSet.has(item.id) || item.id === coverItemId)
          .map((item) => {
            if (!selectedItemIdSet.has(item.id)) return item
            return {
              ...item,
              diff_cover_id: coverItemId
            }
          })
        return dedupeItemsById(nextItems)
      })
      setItemCache((prev) => {
        const nextCache = { ...prev }
        if (merging) {
          Object.values(nextCache).forEach((item) => {
            if (selectedItemIdSet.has(item.id) || (item.diff_cover_id != null && groupCoverIds.includes(item.diff_cover_id))) delete nextCache[item.id]
          })
          return nextCache
        }
        const groupItems = withDiffCoverFirst(createDiffGroupItems, coverItemId).map((item) => ({
          ...item,
          diff_cover_id: coverItemId
        }))

        createDiffGroupItems.forEach((item) => {
          nextCache[item.id] = {
            ...(nextCache[item.id] ?? item),
            diff_cover_id: coverItemId
          }
        })

        const coverItem = nextCache[coverItemId] ?? createDiffGroupItems.find((item) => item.id === coverItemId)
        if (coverItem) {
          nextCache[coverItemId] = {
            ...coverItem,
            diff_cover_id: coverItemId,
            diff_items: groupItems
          } as ItemDetail
        }

        return nextCache
      })
      selectSingleListItem(coverItemId)
    } finally {
      setIsCreatingDiffGroup(false)
    }
  }, [createDiffGroupCoverId, createDiffGroupItems, currentUser, isCreatingDiffGroup, isCreateDiffGroupDialogOpen, onNavigate, selectedListItemIds, selectSingleListItem])

  const tagRequest = useRef(0)
  const fetchItemTags = useCallback(async (itemId: number) => {
    const requestId = ++tagRequest.current
    if (!currentUser) {
      setItemTags([])
      setItemTagsError('')
      return
    }
    setIsLoadingItemTags(true)
    setItemTagsError('')
    try {
      const data = await request<Array<{ item_id: number; tags: ItemTag[] }>>('/api/item/tags/batch/list', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ item_ids: [itemId] }),
        onUnauthorized: () => onNavigate('/login'),
        onError: message => {
          if (requestId !== tagRequest.current) return
          setItemTags([])
          setItemTagsError(message)
        }
      })
      if (requestId !== tagRequest.current || !Array.isArray(data)) return
      const tags = data.find(entry => entry.item_id === itemId)?.tags
      setItemTags(Array.isArray(tags) ? tags : [])
      setDeletingItemTagIds({})
    } finally {
      if (requestId === tagRequest.current) setIsLoadingItemTags(false)
    }
  }, [currentUser, onNavigate])

  const {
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
  } = useItemTagDialog({
    currentUser,
    selectedItemId,
    isCreatingItemTag,
    onNavigate,
    fetchItemTags
  })

  const fetchItemById = useCallback(async (itemId: number) => {
    if (!currentUser) return
    setIsLoadingSelectedItem(true)
    setSelectedItemError('')
    try {
      const data = await request<ItemDetail>(`/api/item/${itemId}`, {
        onUnauthorized: () => onNavigate('/login'),
        onError: (message) => setSelectedItemError(message),
        validate: (payload) => {
          if (!payload || typeof (payload as ItemDetail).id !== 'number') {
            return 'Invalid item response.'
          }
          return true
        }
      })
      if (!data) return
      setItemCache((prev) => ({ ...prev, [(data as ItemDetail).id]: data as ItemDetail }))
    } finally {
      setIsLoadingSelectedItem(false)
    }
  }, [currentUser, onNavigate])

  const refreshSelectedItem = useCallback(async () => {
    if (selectedItemId === null) return
    await fetchItemById(selectedItemId)
  }, [fetchItemById, selectedItemId])

  const removeFromDiffGroup = useCallback(async (itemId: number) => {
    if (!currentUser) return
    const result = await request(`/api/diff-group/remove/${itemId}`, {
      method: 'DELETE',
      onUnauthorized: () => onNavigate('/login'),
      expect: 'none'
    })
    if (!result) return
    toast('已移出差分组。', { type: 'success' })
    const groupItems = selectedItem?.diff_items ?? []
    const removedItem = groupItems.find((item) => item.id === itemId) ?? null
    const remainingItems = groupItems.filter((item) => item.id !== itemId)
    const removedWasCover = Boolean(removedItem && isDiffCoverItem(removedItem))
    const groupItemIdSet = new Set(groupItems.map((item) => item.id))
    const replacementItem = removedWasCover ? selectGroupReplacementItem(groupItems, itemId) : null

    setItems((prev) => {
      if (!removedItem) return prev
      if (removedWasCover) {
        if (replacementItem) {
          return dedupeItemsById([
            ...prev.filter((item) => !groupItemIdSet.has(item.id) || item.id === replacementItem.id),
            {
              ...replacementItem,
              diff_cover_id: replacementItem.id
            }
          ])
        }
        return dedupeItemsById([
          ...prev.filter((item) => !groupItemIdSet.has(item.id)),
          ...remainingItems.map((item) => ({
            ...item,
            diff_cover_id: null
          }))
        ])
      }
      if (remainingItems.length < 2) {
        return dedupeItemsById([
          ...prev.filter((item) => !groupItemIdSet.has(item.id)),
          ...remainingItems.map((item) => ({
            ...item,
            diff_cover_id: null
          })),
          {
            ...removedItem,
            diff_cover_id: null
          }
        ])
      }
      return dedupeItemsById([
        ...prev.filter((item) => item.id !== itemId),
        {
          ...removedItem,
          diff_cover_id: null
        }
      ])
    })
    setItemCache((prev) => {
      const nextCache = { ...prev }
      if (removedItem) {
        if (removedWasCover) {
          if (replacementItem) {
            groupItems
              .filter((item) => item.id !== itemId)
              .forEach((item) => {
                nextCache[item.id] = {
                  ...(nextCache[item.id] ?? item),
                  diff_cover_id: replacementItem.id
                }
              })
            nextCache[replacementItem.id] = {
              ...(nextCache[replacementItem.id] ?? replacementItem),
              diff_cover_id: replacementItem.id
            }
          } else {
            groupItems
              .filter((item) => item.id !== itemId)
              .forEach((item) => {
                nextCache[item.id] = {
                  ...(nextCache[item.id] ?? item),
                  diff_cover_id: null
                }
              })
          }
        } else {
          nextCache[itemId] = {
            ...(nextCache[itemId] ?? removedItem),
            diff_cover_id: null
          }
          if (remainingItems.length < 2) {
            remainingItems.forEach((item) => {
              nextCache[item.id] = {
                ...(nextCache[item.id] ?? item),
                diff_cover_id: null
              }
            })
          }
        }
      }
      return nextCache
    })
    await refreshSelectedItem()
  }, [currentUser, onNavigate, refreshSelectedItem, selectGroupReplacementItem, selectedItem, dedupeItemsById])

  const dissolveDiffGroup = useCallback(async (itemId: number) => {
    if (!currentUser) return
    const result = await request<ItemSummary[]>(`/api/diff-group/dissolve/${itemId}`, {
      method: 'DELETE',
      onUnauthorized: () => onNavigate('/login'),
    })
    if (!result) return
    toast('差分组已解散。', { type: 'success' })

    const dissolvedItems = dedupeItemsById(
      result.map((item) => ({
        ...item,
        diff_cover_id: null
      }))
    )
    const dissolvedIdSet = new Set(dissolvedItems.map((item) => item.id))
    setItems((prev) => {
      const merged = prev.map((item) => {
        if (item.id !== itemId && !dissolvedIdSet.has(item.id)) return item
        return {
          ...item,
          diff_cover_id: null
        }
      })
      const next = dedupeItemsById([...merged, ...dissolvedItems])
      return next.sort(compareItemsByFilters)
    })
    setItemCache((prev) => {
      const nextCache = { ...prev }
      dissolvedItems.forEach((item) => {
        nextCache[item.id] = {
          ...item,
          diff_cover_id: null,
          diff_items: []
        } as ItemDetail
      })
      return nextCache
    })
    await refreshSelectedItem()
  }, [compareItemsByFilters, currentUser, dedupeItemsById, onNavigate, refreshSelectedItem])

  const moveDiffMember = useCallback(async (id: number, step: -1 | 1) => {
    const expected = selectedItem?.diff_items?.map((item) => item.id) ?? []
    const ids = moveDiffMemberOnePlace(expected, id, step)
    if (!ids) return
    await request(`/api/diff-group/${expected[0]}/order`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ expected_item_ids: expected, item_ids: ids }),
      expect: 'none',
      onError: (message) => toast(message, { type: 'error' }),
      onUnauthorized: () => onNavigate('/login')
    })
    setItemCache((prev) => {
      const cache = { ...prev }
      expected.forEach((member) => { delete cache[member] })
      return cache
    })
    await refreshSelectedItem()
  }, [onNavigate, refreshSelectedItem, selectedItem])

  const changeDiffGroupCover = useCallback(async (currentCoverId: number, newCoverItemId: number) => {
    if (!currentUser) return
    const result = await request(`/api/diff-group/change/${currentCoverId}/cover`, {
      method: 'PUT',
      headers: {
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({
        new_cover_item_id: newCoverItemId
      }),
      onUnauthorized: () => onNavigate('/login'),
      expect: 'none'
    })
    if (!result) return
    toast('已切换首图。', { type: 'success' })
    const groupItems = selectedItem?.diff_items ?? []
    const nextGroupItems = withDiffCoverFirst(groupItems, newCoverItemId).map((item) => ({
      ...item,
      diff_cover_id: newCoverItemId
    }))
    const newCoverItem = nextGroupItems.find((item) => item.id === newCoverItemId)

    setItems((prev) => {
      const withoutOldCover = prev.filter((item) => item.id !== currentCoverId)
      if (!newCoverItem) return withoutOldCover
      const merged = withoutOldCover.filter((item) => item.id !== newCoverItemId)
      merged.push({
        ...newCoverItem,
        diff_cover_id: newCoverItemId
      })
      return dedupeItemsById(merged)
    })
    setItemCache((prev) => {
      const nextCache = { ...prev }
      nextGroupItems.forEach((item) => {
        nextCache[item.id] = {
          ...(nextCache[item.id] ?? item),
          diff_cover_id: newCoverItemId,
          diff_items: nextGroupItems
        } as ItemDetail
      })
      return nextCache
    })
    await refreshSelectedItem()
  }, [currentUser, onNavigate, refreshSelectedItem, selectedItem, dedupeItemsById])

  const assignItemsToDiffGroup = useCallback(async (diffCoverId: number, itemIds: number[]) => {
    if (!currentUser) return
    const targetIds = itemIds.filter((id) => id !== diffCoverId)
    if (targetIds.length === 0) return
    setCreateDiffGroupError('')
    let successCount = 0
    for (const itemId of targetIds) {
      // eslint-disable-next-line no-await-in-loop
      const result = await request(`/api/diff-group/assign/${itemId}`, {
        method: 'PUT',
        headers: {
          'Content-Type': 'application/json'
        },
        body: JSON.stringify({
          diff_cover_id: diffCoverId
        }),
        onUnauthorized: () => onNavigate('/login'),
        onError: (message) => setCreateDiffGroupError(message),
        expect: 'none'
      })
      if (result) successCount += 1
    }
    if (successCount > 0) {
      toast('已移入差分组。', { type: 'success' })
      const targetIdSet = new Set(targetIds)
      setItems((prev) => prev.filter((item) => !targetIdSet.has(item.id)))
      setItemCache((prev) => {
        const nextCache = { ...prev }
        targetIds.forEach((id) => {
          const cachedItem = nextCache[id]
          if (!cachedItem) return
          nextCache[id] = {
            ...cachedItem,
            diff_cover_id: diffCoverId
          }
        })
        return nextCache
      })
      selectSingleListItem(diffCoverId)
      await refreshSelectedItem()
    }
  }, [currentUser, onNavigate, refreshSelectedItem])

  const deleteItemTag = useCallback(async (itemId: number, tagId: number) => {
    if (!currentUser) return
    setItemTagsError('')
    setDeletingItemTagIds((prev) => ({ ...prev, [tagId]: true }))
    try {
      const result = await request('/api/item/tags/batch', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          item_ids: [itemId],
          final_tag_ids: getFinalTagIdsAfterRemoval(itemTags, tagId)
        }),
        onUnauthorized: () => onNavigate('/login'),
        onError: (message) => setItemTagsError(message),
        expect: 'none'
      })
      if (!result) return
      setItemTags((prev) => prev.filter((tag) => tag.id !== tagId))
      toast('已从图片移除标签。', { type: 'success' })
    } finally {
      setDeletingItemTagIds((prev) => {
        if (!prev[tagId]) return prev
        const next = { ...prev }
        delete next[tagId]
        return next
      })
    }
  }, [currentUser, itemTags, onNavigate])

  const { isUploadingImage, handleUploadImage } = usePictureUpload({ currentUser, onNavigate, loadItems })

  const updateMasonryLayout = useCallback((container?: HTMLDivElement | null) => {
    const target = container ?? masonryRef.current
    if (!target) return
    const width = target.clientWidth
    setListContainerWidth(width)
    if (width <= 0) {
      setMasonryColumns(1)
      setMasonryColumnWidth(itemListWidth)
      return
    }
    const metrics = getMasonryMetrics(width, itemListWidth)
    setMasonryColumns(metrics.columns)
    setMasonryColumnWidth(metrics.columnWidth)
  }, [itemListWidth])

  const triggerUploadPicker = useCallback(() => {
    uploadInputRef.current?.click()
  }, [])

  const openCreateItemTagDialog = () => {
    setCreateItemTagName('')
    setCreateItemTagAliases([])
    setCreateItemTagParentId(null)
    setIsCreateItemTagDialogOpen(true)
  }

  const closeCreateItemTagDialog = () => {
    if (isCreatingItemTag) return
    setIsCreateItemTagDialogOpen(false)
  }

  const handleCreateItemTag = async (fetchTags: () => Promise<void>) => {
    if (!currentUser) return
    const trimmed = createItemTagName.trim()
    if (!trimmed) {
      toast('Tag name is required.', { type: 'warning' })
      return
    }

    const aliases = Array.from(new Set(createItemTagAliases.map((alias) => alias.trim()).filter(Boolean)))
    if (aliases.length > 100 || aliases.some((alias) => Array.from(alias).length > 200)) {
      toast('最多 100 个别名，每个最多 200 字。', { type: 'warning' })
      return
    }
    setIsCreatingItemTag(true)
    try {
      const result = await request('/api/tag/add', {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json'
        },
        body: JSON.stringify({
          name: trimmed,
          parent_id: createItemTagParentId,
          aliases
        }),
        onUnauthorized: () => onNavigate('/login'),
        onError: (message) => toast(message, { type: 'error' }),
        expect: 'none'
      })

      if (!result) return

      toast('Tag created.', { type: 'success' })
      setCreateItemTagName('')
      setCreateItemTagAliases([])
      setCreateItemTagParentId(null)
      await fetchTags()
      if (isAddItemTagDialogOpen) {
        const matches = await request<TagMatch[]>('/api/tag/match', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ terms: [trimmed] }), onUnauthorized: () => onNavigate('/login')
        })
        const id = createdTagId(matches, trimmed)
        if (id !== null) {
          setAddItemTagIds((prev) => Array.from(new Set([...prev, String(id)])))
        } else toast('标签已新建，请手动选择，勿重复新建。', { type: 'warning' })
      }
      setIsCreateItemTagDialogOpen(false)
    } finally {
      setIsCreatingItemTag(false)
    }
  }

  const startEditName = () => {
    if (!selectedItem) return
    setNameDraft(selectedItem.name)
    setNameError('')
    setIsEditingName(true)
  }

  const cancelEditName = () => {
    if (!selectedItem) return
    setNameDraft(selectedItem.name)
    setNameError('')
    setIsEditingName(false)
  }

  const saveItemName = async () => {
    if (!currentUser || selectedItemId === null) return
    const trimmed = nameDraft.trim()
    if (!trimmed) {
      setNameError('名称不能为空。')
      return
    }
    if (trimmed === selectedItem?.name) {
      setIsEditingName(false)
      return
    }
    setIsSavingName(true)
    setNameError('')
    try {
      const result = await request(`/api/item/${selectedItemId}`, {
        method: 'PUT',
        headers: {
          'Content-Type': 'application/json'
        },
        body: JSON.stringify({ name: trimmed }),
        onUnauthorized: () => onNavigate('/login'),
        onError: (message, status) => {
          if (status === 403) {
            setNameError('没有权限修改名称。')
          } else {
            setNameError(message)
          }
        },
        expect: 'none'
      })
      if (!result) return

      setItemCache((prev) =>
        selectedItem
          ? {
              ...prev,
              [selectedItem.id]: {
                ...selectedItem,
                name: trimmed
              }
            }
          : prev
      )
      setItems((prev) =>
        prev.map((item) => (item.id === selectedItemId ? { ...item, name: trimmed } : item))
      )
      void fetchItemById(selectedItemId)
      setIsEditingName(false)
    } finally {
      setIsSavingName(false)
    }
  }

  const startEditSourceUrl = () => {
    if (!selectedItem) return
    setSourceUrlDrafts(normalizeSourceUrls(selectedItem.source_url))
    setSourceUrlInput('')
    setSourceUrlError('')
    setIsSourceUrlDialogOpen(true)
  }

  const cancelEditSourceUrl = () => {
    if (!selectedItem) return
    setSourceUrlDrafts(normalizeSourceUrls(selectedItem.source_url))
    setSourceUrlInput('')
    setSourceUrlError('')
    setIsSourceUrlDialogOpen(false)
  }

  const openDeleteItemDialog = (item: ItemSummary | undefined = selectedItem) => {
    if (!item?.allowed_actions?.includes('delete')) return
    setDeleteItemTarget(item)
    setIsDeleteItemDialogOpen(true)
  }

  const closeDeleteItemDialog = () => {
    if (isDeletingItem) return
    setIsDeleteItemDialogOpen(false)
    setDeleteItemTarget(null)
  }

  const saveSourceUrl = async () => {
    if (!currentUser || selectedItemId === null || !selectedItem) return
    const nextUrls = mergeSourceUrls(sourceUrlDrafts, parseSourceUrlInput(sourceUrlInput))

    const currentUrls = normalizeSourceUrls(selectedItem.source_url)
    if (nextUrls.join('|') === currentUrls.join('|')) {
      setIsSourceUrlDialogOpen(false)
      return
    }

    setIsSavingSourceUrl(true)
    setSourceUrlError('')
    try {
      const result = await request(`/api/item/${selectedItemId}/source-url`, {
        method: 'PUT',
        headers: {
          'Content-Type': 'application/json'
        },
        body: JSON.stringify({
          source_url: nextUrls.map((url) => ({ url }))
        }),
        onUnauthorized: () => onNavigate('/login'),
        onError: (message, status) => {
          if (status === 403) {
            setSourceUrlError('没有权限修改来源链接。')
          } else {
            setSourceUrlError(message)
          }
        },
        expect: 'none'
      })
      if (!result) return

      setItemCache((prev) => ({
        ...prev,
        [selectedItem.id]: {
          ...selectedItem,
          source_url: nextUrls.map((url) => ({ url }))
        }
      }))
      setItems((prev) =>
        prev.map((item) =>
          item.id === selectedItemId ? { ...item, source_url: nextUrls.map((url) => ({ url })) } : item
        )
      )
      void fetchItemById(selectedItemId)
      setIsSourceUrlDialogOpen(false)
      setSourceUrlInput('')
    } finally {
      setIsSavingSourceUrl(false)
    }
  }

  const handleDeleteItem = async () => {
    if (!currentUser || !deleteItemTarget) return
    const itemId = deleteItemTarget.id
    setIsDeletingItem(true)
    try {
      const result = await request(`/api/item/${itemId}`, {
        method: 'DELETE',
        onUnauthorized: () => onNavigate('/login'),
        onError: (message) => toast(message, { type: 'error' }),
        expect: 'none'
      })
      if (!result) return

      setItems((prev) => prev.filter((item) => item.id !== itemId))
      setItemCache((prev) => {
        const next = { ...prev }
        delete next[itemId]
        return next
      })
      if (selectedItemId === itemId) setItemTags([])
      setIsDeleteItemDialogOpen(false)
      setDeleteItemTarget(null)
      toast('已移入回收站。', { type: 'success' })
      if (selectedItemId === itemId) onNavigate('/pictures')
      void loadItems(1, false)
    } finally {
      setIsDeletingItem(false)
    }
  }

  const addSourceUrlDraft = () => {
    const parsed = parseSourceUrlInput(sourceUrlInput)
    if (!parsed.length) {
      setSourceUrlError('请输入有效链接。')
      return
    }
    setSourceUrlError('')
    setSourceUrlDrafts((prev) => mergeSourceUrls(prev, parsed))
    setSourceUrlInput('')
  }

  const removeSourceUrlDraft = (value: string) => {
    setSourceUrlDrafts((prev) => prev.filter((item) => item !== value))
  }

  useEffect(() => {
    if (!pathname.startsWith('/pictures')) return
    if (currentUser === undefined) return
    if (selectedItemId !== null && items.length > 0) return
    const nextSignature = `${pathname}${search}|${buildFilterSearch(filters)}`
    if (lastListLoadSignatureRef.current === nextSignature) return
    lastListLoadSignatureRef.current = nextSignature
    void loadItems(1, false)
  }, [pathname, search, currentUser, selectedItemId, items.length, loadItems, filters])

  useEffect(() => {
    const handlePopState = () => {
      setSearch(window.location.search)
    }
    window.addEventListener('popstate', handlePopState)
    return () => window.removeEventListener('popstate', handlePopState)
  }, [])

  useEffect(() => {
    setSearch(window.location.search)
  }, [pathname])

  useEffect(() => {
    if (activeKey !== 'pictures' || selectedItemId !== null) return
    if (search === lastSyncedSearchRef.current) return
    const nextFilters = parseFiltersFromSearch(search)
    // URL 已经与当前筛选一致时，也必须记为已消费；否则用户随后从摘要中清除条件时，
    // 本轮仍会把旧 URL 当作外部导航，再次写回刚被清除的筛选。
    lastSyncedSearchRef.current = search
    if (areFiltersEqual(nextFilters, filters)) return
    // URL 驱动的更新不能经由 setFilters，否则会把同一个 URL 当成本地新筛选再次写入。
    setFiltersState(nextFilters)
  }, [activeKey, search, filters, selectedItemId])

  useEffect(() => {
    if (selectedItemId === null) {
      setItemTags([])
      setItemTagsError('')
      setIsLoadingItemTags(false)
      setDeletingItemTagIds({})
      resetAddItemTagDialog()
      setIsEditingName(false)
      setNameDraft('')
      setNameError('')
      setIsSavingName(false)
      setIsSourceUrlDialogOpen(false)
      setSourceUrlDrafts([])
      setSourceUrlInput('')
      setSourceUrlError('')
      setIsSavingSourceUrl(false)
      setIsDeleteItemDialogOpen(false)
      setIsCreateDiffGroupDialogOpen(false)
      setCreateDiffGroupError('')
      return
    }
    void fetchItemTags(selectedItemId)
    return () => { tagRequest.current += 1 }
  }, [selectedItemId, fetchItemTags, resetAddItemTagDialog])

  useEffect(() => {
    if (!pathname.startsWith('/pictures')) return
    if (selectedItemId !== null) return
    const nextListUrl = `${pathname}${search}`
    if (lastListUrlRef.current === nextListUrl) return
    lastListUrlRef.current = nextListUrl
    window.sessionStorage.setItem('picfolio:lastPicturesListUrl', nextListUrl)
  }, [pathname, search, selectedItemId])

  useEffect(() => {
    if (selectedItemId === null) {
      setSelectedItemError('')
      setIsLoadingSelectedItem(false)
      lastSelectedItemFetchIdRef.current = null
      return
    }
    // A direct detail URL mounts before session checking completes. Do not mark
    // the item as requested until authenticated requests can actually run.
    if (!currentUser) return
    if (lastSelectedItemFetchIdRef.current === selectedItemId) return
    lastSelectedItemFetchIdRef.current = selectedItemId
    void fetchItemById(selectedItemId)
  }, [selectedItemId, currentUser, fetchItemById])

  useEffect(() => {
    if (!selectedItem) return
    setNameDraft(selectedItem.name)
    setNameError('')
    setIsEditingName(false)
    setIsSavingName(false)
    setSourceUrlDrafts(normalizeSourceUrls(selectedItem.source_url))
    setSourceUrlInput('')
    setSourceUrlError('')
    setIsSourceUrlDialogOpen(false)
    setIsSavingSourceUrl(false)
  }, [selectedItem])

  // Initialize the panel only on entry, not when changing a group member.
  const viewingPicture = selectedItemId !== null
  useEffect(() => {
    if (!viewingPicture) return
    const width = contentRef.current?.clientWidth ?? window.innerWidth
    const shouldCollapse = width * 0.3 < 300
    setIsDetailPanelOpen(!shouldCollapse)
  }, [viewingPicture])

  useEffect(() => {
    if (activeKey !== 'pictures') return
    const container = masonryRef.current
    if (!container) return

    const handleScroll = () => {
      if (!hasMoreItems || isLoadingItems || isLoadingMore || itemsError) return
      const remaining = container.scrollHeight - container.scrollTop - container.clientHeight
      if (remaining <= 160) {
        void loadItems(currentPage + 1, true)
      }
    }

    container.addEventListener('scroll', handleScroll)
    return () => {
      container.removeEventListener('scroll', handleScroll)
    }
  }, [activeKey, currentPage, hasMoreItems, isLoadingItems, isLoadingMore, itemsError, loadItems])

  useEffect(() => {
    if (activeKey !== 'pictures') return
    if (selectedItemId !== null) return
    if (!hasMoreItems || isLoadingItems || isLoadingMore || itemsError) return
    const container = masonryRef.current
    if (!container) return

    const rowLayoutSignature = rowLayouts
      .map((row) => `${Math.round(row.height)}:${row.items.length}`)
      .join('|')
    const autoFillKey = `${displayMode}-${currentPage}-${imageItems.length}-${masonryColumns}-${Math.round(renderColumnWidth)}-${rowLayoutSignature}`
    if (lastAutoFillKeyRef.current === autoFillKey) return
    lastAutoFillKeyRef.current = autoFillKey

    const raf = window.requestAnimationFrame(() => {
      const remaining = container.scrollHeight - container.scrollTop - container.clientHeight
      const isShort =
        container.scrollHeight <= container.clientHeight ||
        (displayMode === 'rows' && rowLayoutsHeight > 0 && rowLayoutsHeight <= container.clientHeight)
      if (remaining <= 160 || isShort) {
        void loadItems(currentPage + 1, true)
      }
    })

    return () => window.cancelAnimationFrame(raf)
  }, [
    activeKey,
    selectedItemId,
    currentPage,
    hasMoreItems,
    isLoadingItems,
    isLoadingMore,
    itemsError,
    imageItems.length,
    displayMode,
    masonryColumns,
    renderColumnWidth,
    rowLayoutsHeight,
    rowLayouts,
    loadItems
  ])

  useEffect(() => {
    if (activeKey !== 'pictures') return
    if (selectedItemId !== null) return
    if (!hasMoreItems || isLoadingItems || isLoadingMore || itemsError) return
    const container = masonryRef.current
    if (!container) return

    const isShort =
      container.scrollHeight <= container.clientHeight ||
      (displayMode === 'rows' && rowLayoutsHeight > 0 && rowLayoutsHeight <= container.clientHeight)
    if (!isShort) return

    const raf = window.requestAnimationFrame(() => {
      if (appendInFlightRef.current) return
      void loadItems(currentPage + 1, true)
    })

    return () => window.cancelAnimationFrame(raf)
  }, [
    activeKey,
    selectedItemId,
    hasMoreItems,
    isLoadingItems,
    isLoadingMore,
    itemsError,
    currentPage,
    displayMode,
    rowLayoutsHeight,
    imageItems.length,
    loadItems
  ])

  useEffect(() => {
    lastAutoFillKeyRef.current = ''
  }, [displayMode])

  useEffect(() => {
    if (activeKey !== 'pictures') return
    const container = masonryRef.current
    if (!container) return

    updateMasonryLayout(container)

    const observer = new ResizeObserver(() => {
      updateMasonryLayout(container)
    })
    observer.observe(container)

    return () => {
      observer.disconnect()
    }
  }, [activeKey, imageItems.length, updateMasonryLayout])

  useEffect(() => {
    if (activeKey !== 'pictures') return
    if (selectedItemId !== null) return
    if (imageItems.length === 0) return
    const raf = window.requestAnimationFrame(() => {
      updateMasonryLayout()
    })
    return () => window.cancelAnimationFrame(raf)
  }, [activeKey, selectedItemId, imageItems.length, updateMasonryLayout])

  return {
    mergePictures,
    ITEM_LIST_WIDTH_MIN,
    ITEM_LIST_WIDTH_MAX,
    contentRef,
    uploadInputRef,
    masonryRef,
    filters,
    setFilters,
    filterByDetailTag,
    imageItems,
    selectedListItemIds,
    selectedListItems,
    selectedItemId,
    selectedItem,
    selectedItemPreviewSrc,
    canAddItemTag,
    canBatchAddItemTag,
    canEditItemName,
    canUpdateSourceUrl,
    canDeleteItem,
    canUploadImage,
    canCreateDiffGroup,
    parentSelectOptions,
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
    createDiffGroupItems,
    createDiffGroupCoverId,
    setCreateDiffGroupCoverId,
    createDiffGroupError,
    isCreatingDiffGroup,
    selectedDiffGroupCoverItem,
    itemListWidth,
    setItemListWidth,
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
    masonryColumnItems,
    renderColumnWidth,
    rowLayouts,
    isLoadingItems,
    itemsError,
    isLoadingMore,
    hasMoreItems,
    refreshAfterImageMerge,
    loadItems,
    deleteItemTag,
    fetchItemTags,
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
    handleCreateItemTag,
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
    assignItemsToDiffGroup,
    saveSourceUrl,
    handleDeleteItem,
    refreshSelectedItem,
    removeFromDiffGroup,
    dissolveDiffGroup,
    canReorderDiffGroup: ['ADMIN', 'MANAGER'].includes(currentUser?.role ?? ''),
    moveDiffMember,
    changeDiffGroupCover,
    addSourceUrlDraft,
    removeSourceUrlDraft,
    openFilterDialog,
    closeFilterDialog,
    resetFilterDraft,
    applyFilter
  }
}
