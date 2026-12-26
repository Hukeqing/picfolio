import { useLayoutEffect, useRef } from 'react'
import type { MouseEvent } from 'react'
import ImageViewer from '../../../component/image-viewer'
import type { ItemSummary } from '../types'
import PictureDiffRail from './PictureDiffRail'

type Props = {
  holdPreview?: boolean
  previewSrc?: string
  src: string
  alt: string
  onContextMenu: (event: MouseEvent<HTMLDivElement>) => void
  diffItems?: ItemSummary[]
  currentItemId: number
  awaitingDetail: boolean
  onNavigate?: (path: string, options?: { replace?: boolean }) => void
  onDiffContextMenu?: (event: MouseEvent, item: ItemSummary) => void
}

const PictureDetailMedia = ({ src, previewSrc, holdPreview, alt, onContextMenu, diffItems, awaitingDetail, currentItemId, onNavigate, onDiffContextMenu }: Props) => {
  // Keep the rail mounted across an uncached member request, never across groups.
  const previousGroup = useRef<ItemSummary[]>([])
  const items = awaitingDetail ? previousGroup.current : diffItems ?? []
  const member = items.find(item => item.id === currentItemId)
  useLayoutEffect(() => {
    if (!awaitingDetail) previousGroup.current = diffItems ?? []
  }, [awaitingDetail, diffItems])
  const canShowDiffRail = member && items.length > 1 && onNavigate && onDiffContextMenu

  return (
    <div className="home__detail-media">
      <div className={`home__detail-media-layout ${canShowDiffRail ? 'has-diff-rail' : ''}`}>
        <div className="home__detail-frame" onContextMenu={onContextMenu}>
          <ImageViewer className="home__detail-image" src={src} viewGroup={canShowDiffRail ? items[0].id : undefined}
            previewSrc={previewSrc ?? (canShowDiffRail ? `/api/item/snapshot/${currentItemId}` : undefined)} holdPreview={holdPreview} alt={alt} />
        </div>
        {canShowDiffRail ? (
          <PictureDiffRail
            items={items}
            currentItemId={currentItemId}
            onNavigate={onNavigate}
            onContextMenu={onDiffContextMenu}
          />
        ) : null}
      </div>
    </div>
  )
}

export default PictureDetailMedia
