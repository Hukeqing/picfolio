import Button from '../../../component/button'
import type { MouseEvent as ReactMouseEvent } from 'react'
import { useContextMenu } from '../../../component/context-menu'
import type { ContextMenuItem } from '../../../component/context-menu'
import Tag from '../../../component/tag'
import type { ItemTag } from '../types'

type Props = {
  canAdd: boolean
  tags: ItemTag[]
  loading: boolean
  error: string
  deletingTagIds: Record<number, boolean>
  onAdd: () => void
  onRemove: (tagId: number) => void
  onFilter: (tagId: number) => void
  canManageTags: boolean
  onEdit: (tagId: number, mode: 'name' | 'parent' | 'aliases') => void
}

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

const ParentIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="M3 3.5h4v3H3zM9 9.5h4v3H9zM5 6.5v4.5h4" stroke="currentColor" strokeWidth="1.25" strokeLinejoin="round" />
  </svg>
)

const UnlinkIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="m6.2 5.2 1-1a2.5 2.5 0 0 1 3.5 3.5l-1 1M9.8 10.8l-1 1a2.5 2.5 0 0 1-3.5-3.5l1-1M6 10l4-4" stroke="currentColor" strokeWidth="1.25" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
)

const PictureDetailTags = ({ canAdd, tags, loading, error, deletingTagIds, onAdd, onRemove, onFilter, canManageTags, onEdit }: Props) => {
  const { openMenu } = useContextMenu()

  const openTagMenu = (event: ReactMouseEvent<HTMLSpanElement>, tag: ItemTag) => {
    const canRemove = Boolean(tag.allowed_actions?.includes('delete'))
    const items: ContextMenuItem[] = [{
      key: `filter-item-tag-${tag.id}`,
      label: '筛选包含此标签的图片',
      icon: <FilterIcon />,
      presentation: 'quick',
      onClick: () => onFilter(tag.id)
    }]
    if (canManageTags) {
      items.push(
        { key: `rename-tag-${tag.id}`, label: '重命名标签', icon: <EditIcon />, onClick: () => onEdit(tag.id, 'name') },
        { key: `aliases-tag-${tag.id}`, label: '管理别名', icon: <EditIcon />, onClick: () => onEdit(tag.id, 'aliases') },
        { key: `change-parent-tag-${tag.id}`, label: '更改上级标签', icon: <ParentIcon />, onClick: () => onEdit(tag.id, 'parent') }
      )
    }
    if (canRemove) {
      items.push(
        { key: `tag-separator-${tag.id}`, type: 'separator' },
        {
          key: `remove-item-tag-${tag.id}`,
          label: '从当前图片移除标签',
          icon: <UnlinkIcon />,
          danger: true,
          disabled: Boolean(deletingTagIds[tag.id]),
          onClick: () => onRemove(tag.id)
        }
      )
    }
    openMenu(event, { data: tag, items })
  }

  return (
    <section className="home__detail-section">
      <div className="home__detail-section-bar">
        <div className="home__detail-section-heading">
          <h4 className="home__detail-section-title">标签</h4>
          {!loading ? <span className="home__detail-section-count">{tags.length}</span> : null}
        </div>
        {canAdd ? (
          <Button
            variant="neutral"
            className="home__detail-compact-btn"
            onClick={(event) => {
              event.stopPropagation()
              onAdd()
            }}
          >
            + 添加
          </Button>
        ) : null}
      </div>
      <div className="home__detail-tags">
        {loading
          ? <span className="home__detail-empty">Loading...</span>
          : error
            ? <span className="home__detail-error">{error}</span>
            : tags.length
              ? tags.map((tag) => (
                <Tag
                  key={`item-tag-${tag.id}`}
                  className="home__detail-tag--interactive"
                  variant="neutral"
                  removable={Boolean(tag.allowed_actions?.includes('delete'))}
                  removeLabel={`从当前图片移除标签：${tag.name}`}
                  onRemove={() => onRemove(tag.id)}
                  disabled={Boolean(deletingTagIds[tag.id])}
                  onContextMenu={(event) => {
                    if (deletingTagIds[tag.id]) {
                      event.preventDefault()
                      return
                    }
                    openTagMenu(event, tag)
                  }}
                >
                  {tag.name}
                </Tag>
              ))
              : <span className="home__detail-empty">暂无标签</span>}
      </div>
    </section>
  )
}

export default PictureDetailTags
