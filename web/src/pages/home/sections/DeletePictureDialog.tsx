import Dialog from '../../../component/dialog'
import type { ItemSummary } from '../types'

type Props = {
  open: boolean
  item?: ItemSummary | null
  deleting: boolean
  onClose: () => void
  onConfirm: () => void
}

const DeletePictureDialog = ({ open, item, deleting, onClose, onConfirm }: Props) => (
  <Dialog
    open={open}
    title="移入回收站"
    description={item ? `确定要将「${item.name}」移入回收站吗？图片、标签和来源信息会保留，可在回收站恢复。` : '确定要将该媒体移入回收站吗？'}
    onClose={onClose}
    closeOnOverlay={!deleting}
    closeOnEsc={!deleting}
    actions={[
      { key: 'cancel', label: '取消', variant: 'neutral', status: deleting ? 'disabled' : 'normal', onClick: onClose },
      { key: 'confirm', label: '移入回收站', variant: 'danger', status: deleting ? 'loading' : 'normal', onClick: onConfirm }
    ]}
  />
)

export default DeletePictureDialog
