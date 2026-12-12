import Button from '../../../component/button'
import Tag from '../../../component/tag'
import type { ItemDetail } from '../types'
import { getSourceUrlDomain, normalizeSourceUrls, toExternalSourceUrl } from '../utils'

type Props = {
  item: ItemDetail
  canEdit: boolean
  onEdit: () => void
}

const PictureDetailSources = ({ item, canEdit, onEdit }: Props) => {
  const urls = normalizeSourceUrls(item.source_url)
  return (
    <section className="home__detail-section">
      <div className="home__detail-section-bar">
        <div className="home__detail-section-heading">
          <h4 className="home__detail-section-title">来源链接</h4>
          {urls.length ? <span className="home__detail-section-count">{urls.length}</span> : null}
        </div>
        {canEdit ? <Button variant="neutral" className="home__detail-compact-btn" onClick={onEdit}>编辑</Button> : null}
      </div>
      <div className="home__detail-source-list">
        {urls.length
          ? urls.map((url) => (
            <div key={url} className="home__detail-source-item">
              <Tag variant="neutral">
                <a className="home__detail-source-link" href={toExternalSourceUrl(url)} target="_blank" rel="noreferrer">
                  {getSourceUrlDomain(url)}
                </a>
              </Tag>
            </div>
          ))
          : <span className="home__detail-empty">暂无来源链接</span>}
      </div>
    </section>
  )
}

export default PictureDetailSources
