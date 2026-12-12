import Dialog from '../../../component/dialog'
import Button from '../../../component/button'
import InputField from '../../../component/input-field'
import Tag from '../../../component/tag'

type Props = {
  open: boolean
  saving: boolean
  drafts: string[]
  input: string
  error: string
  onClose: () => void
  onInputChange: (value: string) => void
  onAdd: () => void
  onRemove: (url: string) => void
  onSave: () => void
}

const PictureSourceDialog = ({ open, saving, drafts, input, error, onClose, onInputChange, onAdd, onRemove, onSave }: Props) => (
  <Dialog
    open={open}
    title="编辑来源链接"
    description="添加或移除该图片的来源链接。"
    onClose={onClose}
    closeOnOverlay={!saving}
    closeOnEsc={!saving}
    footer={(
      <div className="home__source-url-actions">
        <Button variant="neutral" status={saving ? 'disabled' : 'normal'} onClick={onClose}>取消</Button>
        <Button variant="primary" status={saving ? 'loading' : 'normal'} onClick={onSave}>保存</Button>
      </div>
    )}
  >
    <div className="home__source-url-dialog">
      <div className="home__source-url-list">
        {drafts.length
          ? drafts.map((url) => <Tag key={url} variant="neutral" removable disabled={saving} onRemove={() => onRemove(url)}>{url}</Tag>)
          : <p className="home__source-url-empty">暂无来源链接</p>}
      </div>
      <div className="home__source-url-input">
        <InputField value={input} onChange={(event) => onInputChange(event.target.value)} placeholder="输入链接，使用逗号或换行分隔" status={error ? 'error' : 'normal'} />
        <Button variant="neutral" status={saving ? 'disabled' : 'normal'} onClick={onAdd}>添加</Button>
      </div>
      {error ? <p className="home__detail-error">{error}</p> : null}
    </div>
  </Dialog>
)

export default PictureSourceDialog
