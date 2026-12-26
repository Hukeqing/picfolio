import { useCallback, useEffect, useRef, useState } from 'react'
import Button from '../../../component/button'
import { useContextMenu } from '../../../component/context-menu'
import Dialog from '../../../component/dialog'
import EmptyState from '../../../component/empty-state'
import Loading from '../../../component/loading'
import request from '../../../utils/request'
import toast from '../../../utils/toast'
import type { DeletedItem, ItemSummary } from '../types'
import { getSourceUrlDomain, isImageItem, normalizeSourceUrls } from '../utils'
import NavigationIcon from './NavigationIcon'
import PageHeaderActions from './PageHeaderActions'

type Props = {
  onNavigate: (path: string) => void
}

type PendingAction = { item: ItemSummary; kind: 'restore' | 'purge' }

const dateFormatter = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })
const videoTypes = new Set(['MP4', 'MKV', 'WEBM', 'AVI', 'MOV'])
const isVideoItem = ({ file_type }: ItemSummary) => typeof file_type === 'number'
  ? file_type >= 0x1000001 && file_type <= 0x1000005
  : videoTypes.has(file_type.toUpperCase())

function TrashMedia({ item, expanded = false }: { item: ItemSummary; expanded?: boolean }) {
  const [failed, setFailed] = useState(false)
  const src = `/api/item/trash/${item.id}/preview${expanded ? '?full=true' : ''}`

  if (!failed && isImageItem(item)) {
    return <img src={src} alt={expanded ? item.name : ''} loading={expanded ? 'eager' : 'lazy'} decoding="async" onError={() => setFailed(true)} />
  }
  if (!failed && expanded && isVideoItem(item)) {
    return <video src={src} controls preload="metadata" playsInline aria-label={item.name} onError={() => setFailed(true)} />
  }
  return (
    <span className="home__trash-placeholder">
      <NavigationIcon name="pictures" />
      <span>{!failed && isVideoItem(item) ? '预览视频' : '暂无预览'}</span>
    </span>
  )
}

export default function TrashSection({ onNavigate }: Props) {
  const { openMenu } = useContextMenu()
  const [items, setItems] = useState<DeletedItem[]>([])
  const [isLoading, setIsLoading] = useState(true)
  const [loadFailed, setLoadFailed] = useState(false)
  const previewOrigin = useRef<DOMRect>()
  const [previewOpen, setPreviewOpen] = useState(false)
  const [preview, setPreview] = useState<ItemSummary | null>(null)
  const [pendingAction, setPendingAction] = useState<PendingAction | null>(null)
  const [isSubmitting, setIsSubmitting] = useState(false)

  const load = useCallback(async () => {
    setIsLoading(true)
    setLoadFailed(false)
    try {
      const result = await request<DeletedItem[]>('/api/item/trash', {
        onUnauthorized: () => onNavigate('/login')
      })
      if (Array.isArray(result)) setItems(result)
      else setLoadFailed(true)
    } finally {
      setIsLoading(false)
    }
  }, [onNavigate])

  useEffect(() => { void load() }, [load])

  const execute = async () => {
    if (!pendingAction || isSubmitting) return
    setIsSubmitting(true)
    try {
      const { item, kind } = pendingAction
      const result = await request(`/api/item/${item.id}/${kind}`, {
        method: kind === 'restore' ? 'POST' : 'DELETE',
        expect: 'none',
        onUnauthorized: () => onNavigate('/login')
      })
      if (!result) return

      setItems(previous => previous.filter(entry => entry.item.id !== item.id))
      setPendingAction(null)
      toast(kind === 'restore' ? '已恢复到图片库。' : '已永久删除该项目。', { type: 'success' })
    } finally {
      setIsSubmitting(false)
    }
  }

  const restoring = pendingAction?.kind === 'restore'

  return (
    <section className="home__panel home__panel--trash">
      <PageHeaderActions>
        {items.length > 0 || (!isLoading && !loadFailed)
          ? <div className="home__page-metrics"><span>{items.length} 个项目</span></div>
          : null}
        <Button variant="neutral" status={isLoading ? 'loading' : 'normal'} disabled={isSubmitting} onClick={() => void load()}>刷新</Button>
      </PageHeaderActions>

      {items.length === 0 ? (
        <div className="home__trash-empty">
          {isLoading ? <Loading variant="centered" message="正在加载回收站" /> : (
            <EmptyState kind="trash" message={loadFailed ? '回收站加载失败' : '回收站为空'}
              action={loadFailed ? <Button variant="neutral" onClick={() => void load()}>重试</Button> : undefined} />
          )}
        </div>
      ) : (
        <ul className="home__trash-grid" aria-label="已删除项目" aria-busy={isLoading}>
          {items.map(({ item, deleted_at }) => {
            const source = normalizeSourceUrls(item.source_url)[0]
            const date = new Date(deleted_at * 1000)
            const metadata = [
              item.width && item.height ? `${item.width} × ${item.height}` : null,
              source ? getSourceUrlDomain(source) : null
            ].filter(Boolean).join(' · ')
            const canPreview = isImageItem(item) || isVideoItem(item)

            return (
              <li className="home__trash-card" key={item.id}>
                {canPreview ? (
                  <button type="button" className="home__trash-media home__trash-media--button"
                    aria-label={`预览 ${item.name}`} onClick={(event) => {
                      previewOrigin.current = event.currentTarget.getBoundingClientRect()
                      setPreview(item)
                      setPreviewOpen(true)
                    }}>
                    <TrashMedia item={item} />
                  </button>
                ) : (
                  <div className="home__trash-media"><TrashMedia item={item} /></div>
                )}
                <div className="home__trash-card-body">
                  <h3 title={item.name}>{item.name}</h3>
                  <p>删除于 <time dateTime={date.toISOString()}>{dateFormatter.format(date)}</time></p>
                  {metadata ? <p title={metadata}>{metadata}</p> : null}
                  <div className="home__trash-actions">
                    <Button variant="primary" onClick={() => setPendingAction({ item, kind: 'restore' })}>恢复</Button>
                    <Button variant="neutral" aria-label={`更多操作：${item.name}`} aria-haspopup="menu"
                      onClick={event => openMenu(event, {
                        anchorToTarget: true,
                        items: [{ key: 'purge', label: '永久删除', danger: true, onClick: () => setPendingAction({ item, kind: 'purge' }) }]
                      })}>更多</Button>
                  </div>
                </div>
              </li>
            )
          })}
        </ul>
      )}
      <Dialog open={previewOpen} motionOrigin={previewOrigin.current} title={preview?.name ?? '预览'} size="lg" onClose={() => setPreviewOpen(false)}>
        {preview ? (
          <div className="home__trash-media home__trash-media--expanded">
            <TrashMedia key={preview.id} item={preview} expanded />
          </div>
        ) : null}
      </Dialog>
      <Dialog
        open={pendingAction !== null}
        title={restoring ? '恢复项目' : '永久删除项目'}
        description={restoring
          ? `将“${pendingAction?.item.name ?? ''}”恢复到图片库。`
          : `将永久删除“${pendingAction?.item.name ?? ''}”及其文件和标签关联。此操作无法撤销。`}
        onClose={() => { if (!isSubmitting) setPendingAction(null) }}
        closeOnEsc={!isSubmitting}
        closeOnOverlay={!isSubmitting}
        actions={[
          { key: 'cancel', label: '取消', variant: 'neutral', status: isSubmitting ? 'disabled' : 'normal', onClick: () => setPendingAction(null) },
          { key: 'confirm', label: restoring ? '恢复' : '永久删除', variant: restoring ? 'primary' : 'danger',
            status: isSubmitting ? 'loading' : 'normal', onClick: () => void execute() }
        ]}
      />
    </section>
  )
}
