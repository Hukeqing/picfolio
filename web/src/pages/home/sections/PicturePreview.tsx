import type { CSSProperties, ReactNode, Ref } from 'react'
import type { ItemSummary } from '../types'

type Props = {
  item: ItemSummary
  className: string
  style?: CSSProperties
  loaded: boolean
  failed: boolean
  imageRef: Ref<HTMLImageElement>
  onLoad: () => void
  onError: () => void
  badge: ReactNode
}

const PicturePreview = ({ item, className, style, loaded, failed, imageRef, onLoad, onError, badge }: Props) => (
  <div className={className} style={style}>
    {!loaded && !failed ? <div className="home__preview-placeholder" aria-hidden="true" /> : null}
    <img
      className={`home__preview ${loaded ? 'home__preview--loaded' : ''}`}
      src={`/api/item/snapshot/${item.id}`}
      alt={item.name}
      loading="lazy"
      ref={imageRef}
      onLoad={onLoad}
      onError={onError}
    />
    {failed ? <div className="home__preview-fallback">Image unavailable</div> : null}
    {badge}
  </div>
)

export default PicturePreview
