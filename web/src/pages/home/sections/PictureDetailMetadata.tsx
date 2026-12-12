import type { ItemDetail } from '../types'
import { formatBinarySize, formatDateTime, isImageItem } from '../utils'

const PictureDetailMetadata = ({ item }: { item: ItemDetail }) => (
  <section className="home__detail-section home__detail-section--metadata">
    <div className="home__detail-section-bar">
      <h4 className="home__detail-section-title">文件信息</h4>
      <span className="home__detail-section-hint">Asset metadata</span>
    </div>
    <div className="home__detail-grid">
      <div className="home__detail-field"><span className="home__detail-label">编号</span><strong className="home__detail-value">#{item.id}</strong></div>
      <div className="home__detail-field"><span className="home__detail-label">类型</span><strong className="home__detail-value">{String(item.file_type)}</strong></div>
      <div className="home__detail-field"><span className="home__detail-label">尺寸</span><strong className="home__detail-value">{item.width} × {item.height}</strong></div>
      <div className="home__detail-field"><span className="home__detail-label">文件大小</span><strong className="home__detail-value">{formatBinarySize(item.file_size)}</strong></div>
      <div className="home__detail-field"><span className="home__detail-label">创建者</span><strong className="home__detail-value">{item.creator ?? '-'}</strong></div>
      <div className="home__detail-field"><span className="home__detail-label">更新时间</span><strong className="home__detail-value">{formatDateTime(item.updated_at)}</strong></div>
      {!isImageItem(item) ? <div className="home__detail-field"><span className="home__detail-label">时长</span><strong className="home__detail-value">{item.duration ?? '-'}</strong></div> : null}
    </div>
  </section>
)

export default PictureDetailMetadata
