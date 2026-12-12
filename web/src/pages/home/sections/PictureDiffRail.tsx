import type { MouseEvent as ReactMouseEvent } from 'react'
import type { ItemSummary } from '../types'
import { isDiffCoverItem } from '../utils'

type Props = {
  items: ItemSummary[]
  currentItemId: number
  onNavigate: (path: string, options?: { replace?: boolean }) => void
  onContextMenu: (event: ReactMouseEvent, item: ItemSummary) => void
}

const PictureDiffRail = ({ items, currentItemId, onNavigate, onContextMenu }: Props) => {
  if (items.length < 2) return null

  return (
    <aside className="home__diff-rail" aria-label="同组差分图">
      <div className="home__diff-rail-header">
        <strong>同组差分</strong>
        <span>{`${items.length} 张`}</span>
      </div>
      <div className="home__diff-rail-list" role="list" aria-label="选择同组差分图">
        {items.map((diffItem, index) => {
          const isCurrent = diffItem.id === currentItemId
          const isCover = isDiffCoverItem(diffItem)
          return (
            <button
              key={`detail-diff-rail-${diffItem.id}`}
              type="button"
              className={`home__diff-rail-item ${isCurrent ? 'is-active' : ''} ${isCover ? 'is-cover' : ''}`}
              aria-current={isCurrent ? 'true' : undefined}
              aria-label={`${isCover ? '首图，' : ''}${isCurrent ? '当前查看，' : ''}${diffItem.name}，第 ${index + 1} 张`}
              onClick={() => onNavigate(`/pictures/${diffItem.id}`, { replace: true })}
              onContextMenu={(event) => onContextMenu(event, diffItem)}
            >
              <span className="home__diff-rail-image-wrap">
                <img className="home__diff-rail-image" src={`/api/item/snapshot/${diffItem.id}`} alt="" loading="lazy" />
                <span className="home__diff-rail-order">{String(index + 1).padStart(2, '0')}</span>
                {isCover ? <span className="home__diff-rail-badge">首图</span> : null}
              </span>
              <span className="home__diff-rail-caption">
                <span>{`#${diffItem.id}`}</span>
                <strong title={diffItem.name}>{diffItem.name}</strong>
              </span>
            </button>
          )
        })}
      </div>
    </aside>
  )
}

export default PictureDiffRail
