import Dialog from '../../../component/dialog'
import type { useMergePictures } from '../hooks/useMergePictures'

type Props = { merge: ReturnType<typeof useMergePictures> }

export default function MergePicturesDialog({ merge }: Props) {
  const { items, targetId, setTargetId, busy, error, close, submit } = merge
  const target = items.find((item) => String(item.id) === targetId)
  const grouped = items.some((item) => item.diff_cover_id != null)
  return <Dialog open={items.length > 0} title="合并图片" size="lg"
    description="选择一张保留图片，其余所选图片的标签和来源链接将去重后汇入，再移入回收站。"
    onClose={close} closeOnEsc={!busy} closeOnOverlay={!busy}
    actions={[
      { key: 'cancel', label: '取消', variant: 'neutral', status: busy ? 'disabled' : 'normal', onClick: close },
      { key: 'merge', label: `合并并移入回收站 ${Math.max(0, items.length - 1)} 张`, variant: 'danger', status: busy ? 'loading' : 'normal', onClick: () => void submit() }
    ]}>
    <div className="home__diff-dialog">
      <div className="home__diff-dialog-summary"><div className="home__diff-dialog-summary-body">
        <strong>{target ? `保留：${target.name}（#${target.id}）` : '请选择保留图片'}</strong>
        <span>点击下方图片更换保留目标。被移入回收站的图片可以恢复。</span>
      </div></div>
      {grouped ? <p className="home__merge-pictures-note">仅处理所选图片，未选中的差分组成员会保留，首图关系自动调整。保留图片收到的标签会按现有规则同步到其差分组。</p> : null}
      <div className="home__diff-dialog-grid">{items.map((item) => {
        const keep = String(item.id) === targetId
        return <button key={item.id} type="button" className={`home__diff-dialog-card ${keep ? 'is-cover' : ''}`}
          aria-label={`保留「${item.name}」#${item.id}`} aria-pressed={keep} disabled={busy} onClick={() => setTargetId(String(item.id))}>
          <div className="home__diff-dialog-card-media">
            <img className="home__diff-dialog-card-image" src={`/api/item/snapshot/${item.id}`} alt={item.name} loading="lazy" />
            <span className="home__diff-dialog-cover-badge">{keep ? '保留' : '移入回收站'}</span>
          </div>
          <div className="home__diff-dialog-card-body"><strong className="home__diff-dialog-card-title">{item.name}</strong><span className="home__diff-dialog-card-meta">#{item.id}</span></div>
        </button>
      })}</div>
      {error ? <p className="home__error" role="alert">{error}</p> : null}
    </div>
  </Dialog>
}
