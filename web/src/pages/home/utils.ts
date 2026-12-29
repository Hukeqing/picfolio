import type { MenuItem } from '../../App'
import type { NavMenuItem } from '../../component/nav-menu'
import type { SelectFieldOption } from '../../component/select-field'
import type {
  ItemFilters,
  ItemSummary,
  ItemTag,
  TaskInfo,
  TagTreeNode,
  TagWorkspaceSummary
} from './types'

const imageFileTypes = new Set(['JPEG', 'PNG', 'WEBP', 'GIF', 'AVIF', 'HEIC', 'PSD'])
const imageFileTypeCodes = new Set([1, 2, 3, 4, 5, 6, 7])

export const PAGE_SIZE = 10
export const MASONRY_MAX_WIDTH = 360
export const MASONRY_GAP = 10

export const defaultFilters: ItemFilters = {
  order: 'desc',
  tagIds: [],
  startTime: '',
  endTime: ''
}

export const roleOptions: SelectFieldOption[] = [
  { key: '1', label: 'UNKNOWN (1)' },
  { key: '2', label: 'VISITOR (2)' },
  { key: '3', label: 'USER (3)' },
  { key: '4', label: 'MANAGER (4)' },
  { key: '5', label: 'ADMIN (5)' }
]

export const orderOptions: SelectFieldOption[] = [
  { key: 'desc', label: '从新到旧' },
  { key: 'asc', label: '从旧到新' }
]

export const isImageItem = (item: ItemSummary): boolean => {
  if (typeof item.file_type === 'string') {
    return imageFileTypes.has(item.file_type.toUpperCase())
  }
  if (typeof item.file_type === 'number') {
    return imageFileTypeCodes.has(item.file_type)
  }
  return false
}

const similarityTypes = new Set<string | number>([1, 2, 3, 7, 'JPEG', 'PNG', 'WEBP', 'PSD'])

export const canFindSimilar = (item: ItemSummary): boolean =>
  item.diff_cover_id == null && similarityTypes.has(typeof item.file_type === 'string' ? item.file_type.toUpperCase() : item.file_type)

export function similarityDiffSelection<T extends { id: number; cover: number | null }>(items: T[], selected: T[]) {
  const members = selected.length === 1 ? items : selected
  if (members.length < 2 || members.some(item => item.cover != null)) return null
  const primary = selected.length === 1
    ? selected[0].id
    : members.reduce((min, item) => Math.min(min, item.id), Infinity)
  return { members, primary }
}

export const removesSimilarityReference = (reference: number | undefined, action: string, ids: number[], primary: number): boolean =>
  reference !== undefined && ids.includes(reference) &&
  (['delete', 'create', 'assign', 'merge'].includes(action) || (['combine', 'merge_set', 'keep'].includes(action) && primary !== reference))

export const isDiffCoverItem = (item: ItemSummary): boolean =>
  item.diff_cover_id != null && item.diff_cover_id === item.id

/**
 * 图片列表的删除入口只根据服务端返回的权限展示；差分组内的图片保留入口但不可操作，
 * 避免用户在列表中意外破坏分组关系。
 */
export const getListItemDeleteActionState = (item: ItemSummary) => ({
  visible: Boolean(item.allowed_actions?.includes('delete')),
  disabled: item.diff_cover_id != null
})

export const getItemDetailMediaUrl = (item: Pick<ItemSummary, 'id' | 'file_type'>): string =>
  item.file_type === 'PSD' ? `/api/item/snapshot/${item.id}` : `/api/item/detail/${item.id}`

export const formatDateOnly = (date: Date): string => {
  const pad = (num: number) => String(num).padStart(2, '0')
  const yyyy = date.getFullYear()
  const mm = pad(date.getMonth() + 1)
  const dd = pad(date.getDate())
  return `${yyyy}-${mm}-${dd}`
}

export const normalizeDateParam = (value?: string | null): string => {
  if (!value) return ''
  const trimmed = value.trim()
  if (!trimmed) return ''
  if (/^\d{10,}$/.test(trimmed)) {
    const seconds = Number(trimmed)
    if (!Number.isFinite(seconds)) return ''
    const date = new Date(seconds * 1000)
    if (Number.isNaN(date.getTime())) return ''
    return formatDateOnly(date)
  }
  const match = trimmed.match(/^(\d{4})-(\d{2})-(\d{2})$/)
  if (match) {
    const year = Number(match[1])
    const month = Number(match[2])
    const day = Number(match[3])
    if (month < 1 || month > 12) return ''
    const maxDay = new Date(year, month, 0).getDate()
    if (day < 1 || day > maxDay) return ''
    return trimmed
  }
  return ''
}

export type PictureSelectionOptions = {
  shiftKey?: boolean
  metaKey?: boolean
  ctrlKey?: boolean
}

export type PictureSelectionResult = {
  selectedIds: number[]
  anchorId: number | null
}

export const applyPictureSelection = (
  orderedIds: number[],
  selectedIds: number[],
  anchorId: number | null,
  itemId: number,
  options: PictureSelectionOptions = {}
): PictureSelectionResult => {
  if (options.shiftKey) {
    const targetIndex = orderedIds.indexOf(itemId)
    if (targetIndex < 0) return { selectedIds, anchorId }
    const nextAnchorId = anchorId ?? selectedIds[0] ?? itemId
    const anchorIndex = orderedIds.indexOf(nextAnchorId)
    if (anchorIndex < 0) return { selectedIds: [itemId], anchorId: itemId }
    const start = Math.min(anchorIndex, targetIndex)
    const end = Math.max(anchorIndex, targetIndex)
    return { selectedIds: orderedIds.slice(start, end + 1), anchorId: nextAnchorId }
  }

  if (options.metaKey || options.ctrlKey) {
    const nextSelectedIds = selectedIds.includes(itemId)
      ? selectedIds.filter((id) => id !== itemId)
      : [...selectedIds, itemId]
    return { selectedIds: nextSelectedIds, anchorId: itemId }
  }

  return {
    selectedIds: selectedIds.length === 1 && selectedIds[0] === itemId ? [] : [itemId],
    anchorId: itemId
  }
}

export const retainPictureSelection = (selectedIds: number[], availableIds: Set<number>): number[] =>
  selectedIds.filter((id) => availableIds.has(id))

export const normalizeSourceUrls = (value?: Array<{ url: string } | string>): string[] => {
  if (!Array.isArray(value)) return []
  return value
    .map((entry) => {
      if (typeof entry === 'string') return entry
      if (!entry || typeof entry !== 'object') return ''
      if ('url' in entry) return String((entry as { url?: string }).url ?? '')
      return ''
    })
    .map((entry) => entry.trim())
    .filter(Boolean)
}

export const getSourceUrlDomain = (value: string): string => {
  const trimmed = value.trim()
  if (!trimmed) return ''
  try {
    return new URL(trimmed).hostname || trimmed
  } catch {
    return trimmed
  }
}

export const toExternalSourceUrl = (value: string): string => {
  const trimmed = value.trim()
  if (!trimmed) return ''
  if (/^(https?:)?\/\//i.test(trimmed)) return trimmed
  return `https://${trimmed}`
}

export const parseSourceUrlInput = (value: string): string[] => {
  return value
    .split(/[\n,]/)
    .map((entry) => entry.trim())
    .filter(Boolean)
}

export const mergeSourceUrls = (base: string[], extra: string[]): string[] => {
  const seen = new Set<string>()
  const result: string[] = []
  base.concat(extra).forEach((entry) => {
    if (!entry) return
    if (seen.has(entry)) return
    seen.add(entry)
    result.push(entry)
  })
  return result
}

export const parseFiltersFromSearch = (search: string): ItemFilters => {
  const params = new URLSearchParams(search)
  const orderValue = params.get('order')
  const order = orderValue === 'asc' || orderValue === 'desc' ? orderValue : defaultFilters.order
  const tagIds = (params.get('tag_ids') ?? '')
    .split(',')
    .map((item) => item.trim())
    .filter(Boolean)
  const startTime = normalizeDateParam(params.get('start_date') ?? params.get('start_time'))
  const endTime = normalizeDateParam(params.get('end_date') ?? params.get('end_time'))
  return {
    order,
    tagIds,
    startTime,
    endTime
  }
}

export const buildFilterSearch = (filters: ItemFilters): string => {
  const params = new URLSearchParams()
  if (filters.order && filters.order !== defaultFilters.order) {
    params.set('order', filters.order)
  }
  if (filters.tagIds.length > 0) params.set('tag_ids', filters.tagIds.join(','))
  if (filters.startTime) params.set('start_date', filters.startTime)
  if (filters.endTime) params.set('end_date', filters.endTime)
  const raw = params.toString()
  return raw ? `?${raw}` : ''
}

export const replacePictureTagFilter = (filters: ItemFilters, tagIds: string[]): ItemFilters => ({
  ...filters,
  tagIds: Array.from(new Set(tagIds))
})

export const areFiltersEqual = (left: ItemFilters, right: ItemFilters): boolean => {
  if (left.order !== right.order) return false
  if (left.startTime !== right.startTime) return false
  if (left.endTime !== right.endTime) return false
  if (left.tagIds.length !== right.tagIds.length) return false
  for (let i = 0; i < left.tagIds.length; i += 1) {
    if (left.tagIds[i] !== right.tagIds[i]) return false
  }
  return true
}

export const toDayBoundaryUnixSeconds = (value: string, boundary: 'start' | 'end') => {
  const trimmed = value.trim()
  if (!trimmed) return ''
  const match = trimmed.match(/^(\d{4})-(\d{2})-(\d{2})$/)
  if (!match) return ''

  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  if (!Number.isInteger(year) || !Number.isInteger(month) || !Number.isInteger(day)) return ''

  const maxDay = new Date(year, month, 0).getDate()
  if (month < 1 || month > 12 || day < 1 || day > maxDay) return ''

  const date = boundary === 'start'
    ? new Date(year, month - 1, day, 0, 0, 0)
    : new Date(year, month - 1, day, 23, 59, 59)

  return String(Math.floor(date.getTime() / 1000))
}

export type PictureFilterDraft = {
  tagIds: string[]
  startTime: string
  endTime: string
}

export const createPictureFilterDraft = (filters: ItemFilters): PictureFilterDraft => ({
  tagIds: [...filters.tagIds],
  startTime: filters.startTime,
  endTime: filters.endTime
})

export const validatePictureFilterDraft = (
  draft: PictureFilterDraft
): { draft: PictureFilterDraft; error: string } => {
  const startTime = draft.startTime.trim() ? normalizeDateParam(draft.startTime) : ''
  const endTime = draft.endTime.trim() ? normalizeDateParam(draft.endTime) : ''

  if (draft.startTime.trim() && !startTime) {
    return { draft, error: '请选择有效的开始日期。' }
  }
  if (draft.endTime.trim() && !endTime) {
    return { draft, error: '请选择有效的结束日期。' }
  }
  if (startTime && endTime && startTime > endTime) {
    return { draft, error: '结束日期不能早于开始日期。' }
  }

  return {
    draft: {
      tagIds: Array.from(new Set(draft.tagIds.map((id) => id.trim()).filter(Boolean))),
      startTime,
      endTime
    },
    error: ''
  }
}

export type PictureRowLayoutItem = {
  item: ItemSummary
  width: number
  height: number
}

export type PictureRowLayout = {
  items: PictureRowLayoutItem[]
  height: number
}

export const buildMasonryColumnItems = (
  imageItems: ItemSummary[],
  columnCount: number,
  columnWidth: number
): ItemSummary[][] => {
  const safeColumnCount = Math.max(1, Math.floor(columnCount) || 1)
  const safeColumnWidth = Math.max(0, columnWidth)
  const columns = Array.from({ length: safeColumnCount }, () => ({
    height: 0,
    items: [] as ItemSummary[]
  }))

  for (const item of imageItems) {
    const ratio = item.width > 0 && item.height > 0 ? item.height / item.width : 1
    const estimatedHeight = safeColumnWidth * ratio
    let targetIndex = 0
    for (let index = 1; index < columns.length; index += 1) {
      if (columns[index].height < columns[targetIndex].height) targetIndex = index
    }
    columns[targetIndex].items.push(item)
    columns[targetIndex].height += estimatedHeight + MASONRY_GAP
  }

  return columns.map((column) => column.items)
}

export const buildPictureRowLayouts = (
  imageItems: ItemSummary[],
  itemListWidth: number,
  listContainerWidth: number
): PictureRowLayout[] => {
  if (listContainerWidth <= 0 || imageItems.length === 0) return []
  const targetHeight = Math.max(80, itemListWidth || 220)
  const rows: PictureRowLayout[] = []
  let pendingItems: ItemSummary[] = []
  let pendingRatioSum = 0

  const pushRow = (itemsToFlush: ItemSummary[], ratioSum: number, justify: boolean) => {
    if (itemsToFlush.length === 0 || ratioSum <= 0) return
    const gapTotal = MASONRY_GAP * Math.max(0, itemsToFlush.length - 1)
    const fittedHeight = justify
      ? Math.max(60, (listContainerWidth - gapTotal) / ratioSum)
      : targetHeight
    rows.push({
      height: fittedHeight,
      items: itemsToFlush.map((item) => {
        const ratio = item.width > 0 && item.height > 0 ? item.width / item.height : 1
        return { item, height: fittedHeight, width: fittedHeight * ratio }
      })
    })
  }

  imageItems.forEach((item) => {
    const ratio = item.width > 0 && item.height > 0 ? item.width / item.height : 1
    pendingItems.push(item)
    pendingRatioSum += ratio
    const estimatedWidth = pendingRatioSum * targetHeight + MASONRY_GAP * Math.max(0, pendingItems.length - 1)
    if (estimatedWidth >= listContainerWidth) {
      pushRow(pendingItems, pendingRatioSum, true)
      pendingItems = []
      pendingRatioSum = 0
    }
  })

  pushRow(pendingItems, pendingRatioSum, false)
  return rows
}

export const getPictureRowLayoutsHeight = (rows: PictureRowLayout[]): number =>
  rows.reduce((total, row, index) => total + (index === 0 ? 0 : MASONRY_GAP) + row.height, 0)

export const getMasonryMetrics = (containerWidth: number, itemWidth: number) => {
  if (containerWidth <= 0) return { columns: 1, columnWidth: itemWidth }
  const columns = Math.max(1, Math.ceil((containerWidth + MASONRY_GAP) / (itemWidth + MASONRY_GAP)))
  const totalGap = MASONRY_GAP * (columns - 1)
  return { columns, columnWidth: Math.max(0, (containerWidth - totalGap) / columns) }
}

type BatchItemTagsEntry = { item_id?: number; itemId?: number; tags?: ItemTag[] }

export const getCommonBatchTagIds = (data: unknown, targetIds: number[]): string[] | null => {
  const uniqueTargetIds = Array.from(new Set(targetIds.filter(Number.isFinite)))
  if (uniqueTargetIds.length === 0 || (!Array.isArray(data) && (!data || typeof data !== 'object'))) {
    return null
  }

  const groups = new Map<number, ItemTag[]>()
  if (Array.isArray(data)) {
    for (const rawEntry of data) {
      if (!rawEntry || typeof rawEntry !== 'object') return null
      const entry = rawEntry as BatchItemTagsEntry
      const itemId = Number(entry.item_id ?? entry.itemId)
      if (!Number.isFinite(itemId) || !Array.isArray(entry.tags)) return null
      groups.set(itemId, entry.tags)
    }
  } else {
    for (const [rawItemId, rawTags] of Object.entries(data as Record<string, unknown>)) {
      const itemId = Number(rawItemId)
      if (!Number.isFinite(itemId) || !Array.isArray(rawTags)) return null
      groups.set(itemId, rawTags as ItemTag[])
    }
  }

  if (uniqueTargetIds.some((itemId) => !groups.has(itemId))) return null
  if (uniqueTargetIds.some((itemId) => groups.get(itemId)?.some(
    (tag) => !Number.isSafeInteger(tag?.id) || tag.id <= 0
  ))) return null
  const tagIdSets = uniqueTargetIds.map(
    (itemId) => new Set((groups.get(itemId) ?? []).map((tag) => String(tag.id)))
  )
  const common = new Set(tagIdSets[0] ?? [])
  tagIdSets.slice(1).forEach((next) => {
    for (const id of common) if (!next.has(id)) common.delete(id)
  })
  return Array.from(common)
}

export const prepareItemTagUpdate = (itemIds: number[], initial: string[] | null, draft: string[]) => {
  if (!initial || itemIds.length === 0) return null
  const before = new Set(initial)
  const after = new Set(draft)
  return {
    added: [...after].filter((id) => !before.has(id)).length,
    removed: initial.filter((id) => !after.has(id)).length,
    body: { item_ids: itemIds, final_tag_ids: [...after].map(Number) }
  }
}

export const getFinalTagIdsAfterRemoval = (tags: ItemTag[], removedTagId: number): number[] =>
  Array.from(new Set(tags.map((tag) => tag.id).filter((tagId) => tagId !== removedTagId)))

export const dedupeItemsById = (items: ItemSummary[]): ItemSummary[] => {
  const seen = new Set<number>()
  return items.filter((item) => {
    if (seen.has(item.id)) return false
    seen.add(item.id)
    return true
  })
}

export const compareItemsByCreatedAt = (
  left: ItemSummary,
  right: ItemSummary,
  order: ItemFilters['order'] = 'asc'
): number => {
  const leftTime = Date.parse(left.created_at)
  const rightTime = Date.parse(right.created_at)
  const leftValid = !Number.isNaN(leftTime)
  const rightValid = !Number.isNaN(rightTime)
  if (leftValid && rightValid && leftTime !== rightTime) {
    return order === 'asc' ? leftTime - rightTime : rightTime - leftTime
  }
  if (leftValid !== rightValid) return leftValid ? -1 : 1
  return left.id - right.id
}

export const withDiffCoverFirst = (items: ItemSummary[], coverId: number): ItemSummary[] => {
  const cover = items.find((item) => item.id === coverId)
  if (!cover) return items
  return [cover, ...items.filter((item) => item.id !== coverId)]
}

export const moveDiffMemberOnePlace = (ids: number[], id: number, step: -1 | 1): number[] | null => {
  const index = ids.indexOf(id)
  const next = index + step
  if (index < 1 || next < 1 || next >= ids.length) return null
  const order = [...ids]
  order[index] = ids[next]
  order[next] = id
  return order
}

export const selectDiffGroupReplacementItem = (
  groupItems: ItemSummary[],
  excludeItemId: number
): ItemSummary | null => {
  const candidates = groupItems
    .filter((item) => item.id !== excludeItemId)
  return candidates.length >= 2 ? candidates[0] ?? null : null
}

export const getDefaultDiffGroupCoverId = (items: Pick<ItemSummary, 'id'>[]): number | null => {
  if (!items.length) return null
  return items.reduce((smallestId, item) => Math.min(smallestId, item.id), items[0].id)
}

// Keep dialog targets independent of subsequent selection and list mutations.
export const snapshotDiffGroupItems = (items: ItemSummary[]): ItemSummary[] =>
  items.map((item) => ({ ...item }))

export type DiffGroupActionState = {
  kind: 'assign' | 'create' | 'merge'
  coverId: number | null
  disabled: boolean
  targetIds: number[]
}

export const getDiffGroupActionState = (
  item: ItemSummary,
  selectedItems: ItemSummary[],
  canCreateDiffGroup: boolean
): DiffGroupActionState => {
  const itemIsSelected = selectedItems.some((entry) => entry.id === item.id)
  const targetItems = itemIsSelected ? selectedItems : [item]
  const coverItems = targetItems.filter(isDiffCoverItem)
  const uniqueCoverItem = coverItems.length === 1 ? coverItems[0] : null
  const hasDiffGroupItem = targetItems.some((entry) => entry.diff_cover_id != null)
  const canAssign = targetItems.length >= 2 && uniqueCoverItem !== null &&
    targetItems.every((entry) => entry.id === uniqueCoverItem.id || entry.diff_cover_id == null)
  const canMerge = coverItems.length >= 2 && targetItems.every((entry) => entry.diff_cover_id == null || isDiffCoverItem(entry))
  return {
    kind: canMerge ? 'merge' : canAssign ? 'assign' : 'create',
    coverId: canAssign ? uniqueCoverItem.id : null,
    disabled: !(canMerge || canAssign || (!hasDiffGroupItem && targetItems.length >= 2 && canCreateDiffGroup)),
    targetIds: targetItems.map((entry) => entry.id)
  }
}

export const toTagOptions = (nodes: TagTreeNode[]): SelectFieldOption[] =>
  nodes.map((node) => ({
    key: String(node.id),
    label: node.name,
    ...(node.aliases?.length ? { searchKeywords: node.aliases } : {}),
    children: toTagOptions(node.children ?? [])
  }))

export const findTagPath = (nodes: TagTreeNode[], tagId: number): TagTreeNode[] => {
  for (const node of nodes) {
    if (node.id === tagId) return [node]
    if (node.children?.length) {
      const childPath = findTagPath(node.children, tagId)
      if (childPath.length > 0) return [node, ...childPath]
    }
  }
  return []
}

export const getTagTreeStats = (nodes: TagTreeNode[]): TagWorkspaceSummary => {
  let totalCount = 0
  let maxDepth = 0

  const walk = (branch: TagTreeNode[], depth: number) => {
    maxDepth = Math.max(maxDepth, depth)
    branch.forEach((node) => {
      totalCount += 1
      if (node.children?.length) {
        walk(node.children, depth + 1)
      }
    })
  }

  if (nodes.length > 0) {
    walk(nodes, 1)
  }

  return {
    totalCount,
    rootCount: nodes.length,
    maxDepth
  }
}

export const toNavMenuItems = (items: MenuItem[]): NavMenuItem[] =>
  items.map((item) => ({
    key: item.code,
    // The server menu name may come from a still-running older binary. Keep
    // this product label authoritative on the client during rolling updates.
    label: item.code === 'intakes' ? '收集' : item.name,
    children: item.subMenu?.length ? toNavMenuItems(item.subMenu) : undefined
  }))

export const collectLeafKeys = (items: NavMenuItem[]): string[] => {
  const keys: string[] = []
  for (const item of items) {
    if (item.children?.length) {
      keys.push(...collectLeafKeys(item.children))
    } else {
      keys.push(item.key)
    }
  }
  return keys
}

export const pathToNavKey = (pathname: string, fallback: string): string => {
  const segment = pathname.split('/').filter(Boolean)[0]
  return segment || fallback
}

export const pathToPictureId = (pathname: string): number | null => {
  const match = pathname.match(/^\/pictures\/(\d+)$/)
  if (!match) return null
  const id = Number(match[1])
  return Number.isFinite(id) ? id : null
}

export const pathToTagParentId = (pathname: string): number | null => {
  const match = pathname.match(/^\/tags\/(\d+)$/)
  const id = Number(match?.[1])
  return Number.isSafeInteger(id) && id > 0 ? id : null
}

export const formatDateTime = (value?: string | null): string => {
  if (!value) return '-'
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value
  const pad = (num: number) => String(num).padStart(2, '0')
  const yyyy = date.getFullYear()
  const mm = pad(date.getMonth() + 1)
  const dd = pad(date.getDate())
  const hh = pad(date.getHours())
  const min = pad(date.getMinutes())
  const ss = pad(date.getSeconds())
  return `${yyyy}-${mm}-${dd} ${hh}:${min}:${ss}`
}

export const formatTaskTimestamp = (value?: string | number | null): string => {
  if (value === null || value === undefined || value === '') return '-'
  if (typeof value === 'number') {
    return formatDateTime(new Date(value * 1000).toISOString())
  }
  const trimmed = value.trim()
  if (!trimmed) return '-'
  if (/^\d{10,}$/.test(trimmed)) {
    return formatDateTime(new Date(Number(trimmed) * 1000).toISOString())
  }
  return formatDateTime(trimmed)
}

export const formatBooleanLabel = (value?: boolean): string => {
  if (value === true) return '是'
  if (value === false) return '否'
  return '-'
}

export const formatTaskKindLabel = (kind?: string): string => {
  if (!kind) return '-'
  if (kind === 'import_eagle' || kind === 'eagle_import') return 'Eagle 导入'
  if (kind === 'reimport_unsupported') return '不支持类型重导'
  if (kind === 'generate_snapshot') return '生成预览图'
  if (kind === 'similarity') return '图片相似度分析'
  if (kind === 'generate_missing_snapshots') return '缩略图刷新'
  if (kind === 'refresh_thumbnails') return '重刷缩略图'
  if (kind === 'scan_file_index') return '文件索引扫描'
  if (kind === 'dispatch_events') return '事件调度'
  if (kind === 'crawler') return '内容收集'
  return kind
}

export const formatTaskStatusLabel = (status?: string): string => {
  if (!status) return '-'
  const labels: Record<string, string> = {
    queued: '排队中',
    running: '运行中',
    retrying: '重试中',
    succeeded: '已完成',
    failed: '失败',
    cancel_requested: '取消中',
    cancelled: '已取消'
  }
  return labels[status] ?? status
}

// Compatibility for Job responses from servers predating the category field.
export const isBackgroundTask = (task: TaskInfo): boolean => task.category
  ? task.category === 'background'
  : ['similarity', 'generate_missing_snapshots', 'crawler', 'dispatch_events'].includes(task.kind ?? '')

export function similarityBatchSummary(checkpoint: TaskInfo['checkpoint']) {
  const count = checkpoint?.last_batch
  if (typeof count !== 'number' || !Number.isSafeInteger(count) || count <= 0) return null
  const retryFirst = checkpoint?.retry_first
  return {
    count,
    priority: typeof retryFirst !== 'boolean' ? '未记录' : retryFirst ? '待重试图片' : '新图片',
  }
}

export const getBackgroundTaskState = (task: TaskInfo, now = Date.now() / 1000) => {
  const status = (task.status ?? '').toLowerCase()
  if (task.paused) return { label: status === 'running' ? '本轮结束后暂停' : '已暂停', tone: '' }
  const waiting = typeof task.scheduled_at === 'number' && task.scheduled_at > now
  if (status === 'queued') return { label: waiting ? '等待下次执行' : '等待 Worker', tone: '' }
  if (status === 'running') return { label: '本轮执行中', tone: 'is-running' }
  if (status === 'retrying') return { label: waiting ? '等待重试' : '等待 Worker 重试', tone: 'is-running' }
  if (status === 'failed') return { label: '执行异常', tone: 'is-error' }
  return { label: '调度已停止', tone: 'is-error' }
}

export const getBackgroundTaskSchedule = (task: TaskInfo, now = Date.now() / 1000): string => {
  const status = (task.status ?? '').toLowerCase()
  if (task.paused) return status === 'running' ? '本轮结束后暂停' : '恢复后继续'
  if (status === 'running') return '本轮结束后安排'
  if (!['queued', 'retrying'].includes(status)) return '未安排'
  if (task.scheduled_at === null || task.scheduled_at === undefined) return '等待 Worker 领取'
  const timestamp = formatTaskTimestamp(task.scheduled_at)
  return task.scheduled_at <= now ? `已到期 · ${timestamp}` : timestamp
}

export const formatTaskTriggerLabel = (triggerType?: string): string => {
  if (!triggerType) return '-'
  const labels: Record<string, string> = {
    manual: '手动发起',
    periodic: '系统定时'
  }
  return labels[triggerType] ?? triggerType
}

export const formatBinarySize = (value?: number | null): string => {
  if (value === null || value === undefined) return '-'
  if (!Number.isFinite(value)) return '-'
  const bytes = Math.max(0, value)
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(2)} GiB`
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(2)} MiB`
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(2)} KiB`
  return `${bytes} B`
}

export const getTaskKey = (task: TaskInfo, index: number): string => String(task.id ?? `task-${index}`)
