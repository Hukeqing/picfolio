import Button from '../../../component/button'
import InputField from '../../../component/input-field'
import Tag from '../../../component/tag'
import type { ItemDetail } from '../types'
import { formatDateTime, isDiffCoverItem } from '../utils'

type Props = {
  item: ItemDetail
  canEdit: boolean
  editing: boolean
  nameDraft: string
  nameError: string
  saving: boolean
  onNameChange: (value: string) => void
  onStartEdit: () => void
  onCancelEdit: () => void
  onSave: () => void
}

const PictureDetailHero = ({ item, canEdit, editing, nameDraft, nameError, saving, onNameChange, onStartEdit, onCancelEdit, onSave }: Props) => (
  <header className="home__detail-hero">
    <div className="home__detail-hero-main">
      {canEdit && editing ? (
        <div className="home__detail-name-editor">
          <div className="home__detail-name-input">
            <InputField value={nameDraft} onChange={(event) => onNameChange(event.target.value)} placeholder="输入名称" status={nameError ? 'error' : 'normal'} />
          </div>
          <div className="home__detail-actions">
            <Button variant="primary" status={saving ? 'loading' : 'normal'} onClick={onSave}>保存</Button>
            <Button variant="neutral" status={saving ? 'disabled' : 'normal'} onClick={onCancelEdit}>取消</Button>
          </div>
          {nameError ? <p className="home__detail-error">{nameError}</p> : null}
        </div>
      ) : (
        <div className="home__detail-hero-row">
          <div>
            <span className="home__detail-eyebrow">图片档案</span>
            <h3 className="home__detail-heading">{item.name}</h3>
          </div>
          {canEdit ? <Button variant="neutral" className="home__detail-compact-btn" onClick={onStartEdit}>重命名</Button> : null}
        </div>
      )}
      <p className="home__detail-subtitle">
        <span>#{item.id}</span>
        <span>{String(item.file_type)}</span>
        <span>{formatDateTime(item.created_at)}</span>
      </p>
      {isDiffCoverItem(item) ? (
        <div className="home__detail-status-row"><Tag variant="primary" className="home__detail-status-tag">差分组首图</Tag></div>
      ) : item.diff_cover_id != null ? (
        <div className="home__detail-status-row"><Tag variant="neutral" className="home__detail-status-tag">{`差分组成员 · 首图 #${item.diff_cover_id}`}</Tag></div>
      ) : null}
    </div>
  </header>
)

export default PictureDetailHero
