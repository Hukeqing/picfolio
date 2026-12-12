import EmptyState from '../../../../component/empty-state'
import Loading from '../../../../component/loading'
import { useEffect, useState } from 'react'
import request from '../../../../utils/request'
import Dialog from '../../../../component/dialog'
import Checkbox from '../../../../component/checkbox'
import type { TagBatchParent } from '../../hooks/useTagBatchParent'
import PageHeaderActions from '../PageHeaderActions'
import Button from '../../../../component/button'
import { useContextMenu } from '../../../../component/context-menu'
import { matchesSearchKeyword } from '../../../../utils/search'
import type { ContextMenuItem } from '../../../../component/context-menu'
import type { ItemSummary, TagTreeNode } from '../../types'
import { isImageItem } from '../../utils'

const ChevronRightIcon = () => (
  <svg viewBox="0 0 12 12" fill="none" aria-hidden="true">
    <path d="M4 2.5 7.5 6 4 9.5" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
)

const FilterIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="M2.5 3.25h11l-4.25 4.9v3.35l-2.5 1.25V8.15l-4.25-4.9Z" stroke="currentColor" strokeWidth="1.25" strokeLinejoin="round" />
  </svg>
)

const EditIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="m4 11.95 1.4-.3 6.15-6.15a1.42 1.42 0 0 0-2-2L3.4 9.65l-.3 2.3H4Z" stroke="currentColor" strokeWidth="1.25" strokeLinejoin="round" />
    <path d="m8.75 4.3 2.95 2.95" stroke="currentColor" strokeWidth="1.25" strokeLinecap="round" />
  </svg>
)

const AddIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="M8 3v10M3 8h10" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
  </svg>
)

const RefreshIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="M12.65 6.2A4.9 4.9 0 1 0 13 8" stroke="currentColor" strokeWidth="1.35" strokeLinecap="round" />
    <path d="M12.65 2.8v3.4H9.25" stroke="currentColor" strokeWidth="1.35" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
)

const DeleteIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="M4 4h8M6 4V3h4v1M5 5.5l.6 6.5h4.8l.6-6.5M7 7.25v3M9 7.25v3" stroke="currentColor" strokeWidth="1.25" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
)

type TagColumnBrowserProps = {
  batch: TagBatchParent
  canManageTags: boolean
  isLoadingTags: boolean
  tagTree: TagTreeNode[]
  levelPath: TagTreeNode[]
  missingLevel: boolean
  onBrowseTag: (id: number | null) => void
  openAddTagDialog: (parentId?: number | null, lockParent?: boolean) => void
  fetchTags: () => Promise<void>
  searchKeyword: string
  onSearchKeywordChange: (value: string) => void
  onApplyTagFilter: (node: TagTreeNode) => void
  onOpenEditTagDialog: (tag: TagTreeNode) => void
  onOpenDeleteTagDialog: (tag: TagTreeNode) => void
}

type TagColumnNode = TagTreeNode & {
  searchPath?: TagTreeNode[]
}

const findSearchResults = (nodes: TagTreeNode[], keyword: string, ancestors: TagTreeNode[] = []): TagColumnNode[] => {
  const normalized = keyword.trim().toLowerCase()
  const results: TagColumnNode[] = []

  nodes.forEach((node) => {
    const path = [...ancestors, node]
    if (matchesSearchKeyword([node.name, ...(node.aliases ?? [])], normalized)) {
      results.push({ ...node, searchPath: path })
    }
    results.push(...findSearchResults(node.children ?? [], keyword, path))
  })

  return results
}

const countTags = (nodes: TagTreeNode[]): number =>
  nodes.reduce((total, node) => total + 1 + countTags(node.children ?? []), 0)

const tagNameCollator = new Intl.Collator('zh-CN', { numeric: true, sensitivity: 'base' })

export default function TagColumnBrowser({
  batch,
  canManageTags,
  isLoadingTags,
  tagTree,
  levelPath,
  missingLevel,
  onBrowseTag,
  openAddTagDialog,
  fetchTags,
  searchKeyword,
  onSearchKeywordChange,
  onApplyTagFilter,
  onOpenEditTagDialog,
  onOpenDeleteTagDialog
}: TagColumnBrowserProps) {
  const { openMenu } = useContextMenu()
  const [covers, setCovers] = useState<Record<number, { item_id: number | null; manual: boolean }>>({})
  const [coverTarget, setCoverTarget] = useState<TagTreeNode | null>(null)
  const [coverItems, setCoverItems] = useState<ItemSummary[]>([])
  const [coverPage, setCoverPage] = useState(1)
  const [coverMore, setCoverMore] = useState(false)
  const [coverLoading, setCoverLoading] = useState(false)
  const [coverSaving, setCoverSaving] = useState(false)
  const [coverVersion, setCoverVersion] = useState(0)
  const level = levelPath[levelPath.length - 1] ?? null
  const isGlobalSearch = searchKeyword.trim().length > 0
  const nodes: TagColumnNode[] = [...(isGlobalSearch ? findSearchResults(tagTree, searchKeyword) : level ? level.children ?? [] : missingLevel ? [] : tagTree)]
    .sort((a, b) => tagNameCollator.compare(a.name, b.name) || a.id - b.id)
  const idsKey = nodes.map(node => node.id).join(',')
  const totalTagCount = countTags(tagTree)

  useEffect(() => {
    if (!idsKey) { setCovers({}); return }
    let live = true
    const ids = idsKey.split(',').map(Number)
    void Promise.all(Array.from({ length: Math.ceil(ids.length / 1000) }, (_, index) => request<Array<{ tag_id: number; item_id: number | null; manual: boolean }>>('/api/tag/covers', {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ tag_ids: ids.slice(index * 1000, (index + 1) * 1000) })
    }))).then(results => { if (live) setCovers(Object.fromEntries(results.flatMap(result => result ?? []).map(cover => [cover.tag_id, cover]))) })
    return () => { live = false }
  }, [idsKey, coverVersion])

  useEffect(() => {
    if (!coverTarget) return
    let live = true
    setCoverLoading(true)
    void request<ItemSummary[] | { items?: ItemSummary[] }>(`/api/item/list?page=${coverPage}&page_size=48&order=desc&tag_ids=${coverTarget.id}`).then(result => {
      if (!live) return
      const items = Array.isArray(result) ? result : result?.items ?? []
      setCoverItems(items.filter(isImageItem))
      setCoverMore(items.length === 48)
      setCoverLoading(false)
    })
    return () => { live = false }
  }, [coverTarget, coverPage])

  const saveCover = async (itemId: number | null) => {
    if (!coverTarget || coverSaving) return
    setCoverSaving(true)
    try {
      const result = await request(`/api/tag/${coverTarget.id}/cover`, { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ item_id: itemId }), expect: 'none' })
      if (result) { setCoverTarget(null); setCoverVersion(value => value + 1) }
    } finally { setCoverSaving(false) }
  }

  const openTagMenu = (event: React.MouseEvent, tag: TagTreeNode) => {
    if (canManageTags && batch.selected.length > 1 && batch.selected.includes(tag.id)) {
      openMenu(event, { items: [
        { key: 'batch-parent', label: '批量更改上级标签', icon: <EditIcon />, onClick: batch.open },
        { key: 'merge-tags', label: '合并标签', icon: <EditIcon />, onClick: batch.openMerge },
        { key: 'clear-selection', label: '清空选择', onClick: batch.clear }
      ] })
      return
    }
    if (canManageTags && !batch.selected.includes(tag.id)) batch.selectSingle(tag.id)
    const items: ContextMenuItem[] = [
      {
        key: 'filter',
        label: '应用过滤',
        icon: <FilterIcon />,
        presentation: 'quick',
        onClick: () => onApplyTagFilter(tag)
      },
      {
        key: 'edit',
        label: '编辑标签',
        icon: <EditIcon />,
        presentation: 'quick',
        onClick: () => onOpenEditTagDialog(tag)
      },
      {
        key: 'add-child',
        label: '新增子标签',
        icon: <AddIcon />,
        onClick: () => openAddTagDialog(tag.id, true)
      },
      { key: 'cover', label: '设置背景图片', icon: <EditIcon />, onClick: () => { setCoverPage(1); setCoverItems([]); setCoverTarget(tag) } },
      { key: 'sep-1', type: 'separator' },
      {
        key: 'delete',
        label: '删除标签',
        icon: <DeleteIcon />,
        danger: true,
        onClick: () => onOpenDeleteTagDialog(tag)
      }
    ]

    openMenu(event, { items: canManageTags ? items : items.filter(item => item.key === 'filter'), data: tag })
  }

  const openPaneMenu = (event: React.MouseEvent, parent: TagTreeNode | null) => {
    openMenu(event, {
      items: [
        {
          key: 'create',
          label: parent ? '新增子标签' : '新增根标签',
          icon: <AddIcon />,
          presentation: 'quick',
          onClick: () => openAddTagDialog(parent?.id ?? null, Boolean(parent))
        },
        {
          key: 'refresh',
          label: '刷新标签',
          icon: <RefreshIcon />,
          onClick: () => {
            void fetchTags()
          }
        }
      ]
    })
  }

  return (
    <section className="home__tag-browser">
      <PageHeaderActions>
        <div className="home__page-metrics" aria-label="标签统计">
          <span>{totalTagCount} 个标签</span><span>{tagTree.length} 个顶层分组</span>
          {batch.selected.length > 1 ? <span>已选 {batch.selected.length} 个</span> : null}
        </div>
        <div className="home__page-primary-actions">
          <label className="home__tag-browser-search-wrap home__page-search">
            <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
              <circle cx="7" cy="7" r="4.25" stroke="currentColor" strokeWidth="1.5" />
              <path d="m10.25 10.25 3 3" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
            </svg>
            <input
              className="home__tag-browser-search"
              value={searchKeyword}
              onChange={(event) => onSearchKeywordChange(event.target.value)}
              placeholder="搜索所有层级的标签"
              aria-label="搜索标签"
            />
          </label>
          <Button variant="neutral" status={isLoadingTags ? 'loading' : 'normal'} onClick={() => void fetchTags()}>
            刷新
          </Button>
          {canManageTags ? <Button variant="primary" onClick={() => openAddTagDialog()}>
            新增标签
          </Button> : null}
        </div>
      </PageHeaderActions>

      <div className="home__tag-grid-toolbar">
        <nav className="home__tag-breadcrumbs" aria-label="标签路径">
          <button type="button" onClick={() => onBrowseTag(null)} aria-current={!level && !missingLevel && !isGlobalSearch ? 'page' : undefined}>全部标签</button>
          {isGlobalSearch ? <><ChevronRightIcon /><strong>搜索结果</strong></> : levelPath.map(node => (
            <span className="home__tag-breadcrumb" key={node.id}><ChevronRightIcon /><button type="button" onClick={() => onBrowseTag(node.id)} aria-current={node.id === level?.id ? 'page' : undefined}>{node.name}</button></span>
          ))}
        </nav>
        <div className="home__tag-grid-actions">
          <span>{nodes.length} 个标签</span>
          {batch.selected.length > 1 ? <><Button variant="neutral" onClick={batch.open}>更改上级</Button><Button variant="neutral" onClick={batch.openMerge}>合并</Button><Button variant="neutral" onClick={batch.clear}>取消选择</Button></> : null}
          {!isGlobalSearch && level && canManageTags ? <Button variant="primary" onClick={() => openAddTagDialog(level.id, true)}>新增子标签</Button> : null}
        </div>
      </div>
      <div className="home__tag-grid-scroll" onContextMenu={canManageTags && !missingLevel ? (event) => openPaneMenu(event, level) : undefined}>
        {isLoadingTags ? <Loading message="正在加载标签" variant="centered" /> : nodes.length === 0 ? (
          <EmptyState kind={isGlobalSearch ? 'search' : 'tags'} message={isGlobalSearch ? '没有匹配的标签' : missingLevel ? '此标签不可用' : '此层级还没有标签'} action={!isGlobalSearch && !missingLevel && canManageTags ? <Button variant="primary" onClick={() => openAddTagDialog(level?.id ?? null, Boolean(level))}>新增标签</Button> : undefined} />
        ) : <div className="home__tag-card-grid" key={isGlobalSearch ? 'search' : level?.id ?? 'root'}>
          {nodes.map(node => {
            const cover = covers[node.id]
            const selected = batch.selected.includes(node.id)
            return <article className={`home__tag-card ${selected ? 'home__tag-card--selected' : ''} ${cover?.item_id ? '' : 'home__tag-card--empty'}`} key={node.id} onContextMenu={event => { event.stopPropagation(); openTagMenu(event, node) }}>
              <button className="home__tag-card-main" type="button" aria-pressed={selected} onClick={event => {
                // The second click belongs to the double-click gesture.
                if (event.detail < 2) batch.toggle(node.id)
              }} onDoubleClick={() => {
                // Undo the first click so opening a tag does not change selection.
                batch.toggle(node.id)
                if (node.children?.length) {
                  onBrowseTag(node.id)
                } else {
                  onApplyTagFilter(node)
                }
              }}>
                {cover?.item_id ? <img key={cover.item_id} className="home__tag-card-image" src={`/api/item/snapshot/${cover.item_id}`} alt="" loading="lazy" onError={event => { event.currentTarget.style.display = 'none' }} /> : null}
                <span className="home__tag-card-shade" />
                <span className="home__tag-card-content"><strong>{node.name}</strong>
                  {node.searchPath ? <span>{node.searchPath.slice(0, -1).map(item => item.name).join(' / ') || '顶层标签'}</span> : <span>{node.children?.length ? `${node.children.length} 个子标签` : '标签'}</span>}
                </span>
              </button>
              {canManageTags ? <div className="home__tag-card-check"><Checkbox checked={selected} onChange={() => batch.toggle(node.id)} aria-label={`选择${node.name}`} /></div> : null}
            </article>
          })}
        </div>}
      </div>
      <Dialog open={coverTarget !== null} title="设置标签背景" onClose={() => { if (!coverSaving) setCoverTarget(null) }} closeOnEsc={!coverSaving} closeOnOverlay={!coverSaving}
        actions={[{ key: 'auto', label: '使用最新图片', variant: 'neutral', status: coverSaving ? 'disabled' : 'normal', onClick: () => void saveCover(null) }, { key: 'cancel', label: '关闭', variant: 'neutral', status: coverSaving ? 'disabled' : 'normal', onClick: () => setCoverTarget(null) }]}>
        <p className="home__tag-cover-note">从「{coverTarget?.name}」直接关联的图片中手动选择。自动封面会选取本标签及所有子标签关联的最新图片。</p>
        {coverLoading ? <Loading message="正在加载图片" variant="centered" /> : coverItems.length === 0 ? <EmptyState compact kind="pictures" message="这一页没有可用图片" /> : <div className="home__tag-cover-picker">{coverItems.map(item => <button type="button" key={item.id} disabled={coverSaving} onClick={() => void saveCover(item.id)} title={item.name}><img src={`/api/item/snapshot/${item.id}`} alt={item.name} loading="lazy" /></button>)}</div>}
        <div className="home__tag-cover-pagination"><Button variant="neutral" status={coverPage <= 1 || coverLoading ? 'disabled' : 'normal'} onClick={() => setCoverPage(value => value - 1)}>上一页</Button><span>第 {coverPage} 页</span><Button variant="neutral" status={!coverMore || coverLoading ? 'disabled' : 'normal'} onClick={() => setCoverPage(value => value + 1)}>下一页</Button></div>
      </Dialog>
    </section>
  )
}
