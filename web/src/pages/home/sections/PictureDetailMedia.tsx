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
  currentItemId?: number
  onNavigate?: (path: string, options?: { replace?: boolean }) => void
  onDiffContextMenu?: (event: MouseEvent, item: ItemSummary) => void
}

const PictureDetailMedia = ({ src, previewSrc, holdPreview, alt, onContextMenu, diffItems = [], currentItemId, onNavigate, onDiffContextMenu }: Props) => {
  const canShowDiffRail = diffItems.length > 1 && currentItemId !== undefined && onNavigate && onDiffContextMenu

  return (
    <div className="home__detail-media">
      <div className={`home__detail-media-layout ${canShowDiffRail ? 'has-diff-rail' : ''}`}>
        <div className="home__detail-frame" onContextMenu={onContextMenu}>
          <ImageViewer className="home__detail-image" src={src} previewSrc={previewSrc} holdPreview={holdPreview} alt={alt} />
        </div>
        {canShowDiffRail ? (
          <PictureDiffRail
            items={diffItems}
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
