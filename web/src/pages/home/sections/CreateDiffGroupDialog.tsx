import type { Dispatch, ReactNode, SetStateAction } from 'react'
import Dialog from '../../../component/dialog'
import Button from '../../../component/button'
import Tag from '../../../component/tag'
import type { ItemSummary } from '../types'
import { isDiffCoverItem } from '../utils'

type Props = {
  open: boolean
  items: ItemSummary[]
  coverId: string
  setCoverId: Dispatch<SetStateAction<string>>
  selectedCoverItem: ItemSummary | null
  creating: boolean
  error: string
  icon: ReactNode
  onClose: () => void
  onCreate: () => void
}

const CreateDiffGroupDialog = ({ open, items, coverId, setCoverId, selectedCoverItem, creating, error, icon, onClose, onCreate }: Props) => {
  const covers = items.filter(isDiffCoverItem)
  const merging = covers.length >= 2
  const plainCount = items.length - covers.length
  return (
  <Dialog
    open={open}
    title={merging ? '合并差分组' : '创建差分组'}
    description={merging ? '各差分组的全部图片将合并，请从现有差分组首图中选择共同首图。' : '默认选择 ID 最小的图片作为首图，你也可以手动切换。'}
    onClose={onClose}
    closeOnOverlay={!creating}
    closeOnEsc={!creating}
    size="lg"
    actions={[
      { key: 'cancel', label: '取消', variant: 'neutral', status: creating ? 'disabled' : 'normal', onClick: onClose },
      { key: 'confirm', label: merging ? '确认合并' : '创建分组', variant: 'primary', status: creating ? 'loading' : 'normal', onClick: onCreate }
    ]}
  >
    <div className="home__diff-dialog">
      <div className="home__diff-dialog-summary">
        <div className="home__diff-dialog-summary-icon">{icon}</div>
        <div className="home__diff-dialog-summary-body">
          <strong>{merging ? `已选择 ${covers.length} 个差分组${plainCount ? `、${plainCount} 张普通图片` : ''}` : `已选择 ${items.length} 张图片`}</strong>
          <span>{merging ? '点击差分组首图设置共同首图；普通图片会一起加入。' : '默认首图为最小 ID；点击下方缩略图可改为其他图片。'}</span>
        </div>
      </div>
      <div className="home__diff-dialog-grid">
        {items.map((item) => {
          const isCover = String(item.id) === coverId
          return (
            <button key={`diff-item-${item.id}`} type="button" className={`home__diff-dialog-card ${isCover ? 'is-cover' : ''}`} onClick={() => setCoverId(String(item.id))} disabled={creating || (merging && !isDiffCoverItem(item))}>
              <div className="home__diff-dialog-card-media">
                <img className="home__diff-dialog-card-image" src={`/api/item/snapshot/${item.id}`} alt={item.name} loading="lazy" />
                {isDiffCoverItem(item) ? <div className="home__preview-badge">差分组</div> : null}
                {isCover ? <div className="home__diff-dialog-cover-badge">首图</div> : null}
              </div>
              <div className="home__diff-dialog-card-body">
                <strong className="home__diff-dialog-card-title">{item.name}</strong>
                <span className="home__diff-dialog-card-meta">{`#${item.id} · ${item.width} × ${item.height}`}</span>
              </div>
            </button>
          )
        })}
      </div>
      <div className="home__diff-dialog-footer-note">{selectedCoverItem ? <Tag variant="primary">{`当前首图：${selectedCoverItem.name} (#${selectedCoverItem.id})`}</Tag> : null}</div>
      {error ? <p className="home__error">{error}</p> : null}
    </div>
  </Dialog>
  )
}

export default CreateDiffGroupDialog
