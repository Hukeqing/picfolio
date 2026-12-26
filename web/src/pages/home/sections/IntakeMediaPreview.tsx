import { useEffect, useRef } from 'react'
import type { KeyboardEvent } from 'react'
import Button from '../../../component/button'
import Checkbox from '../../../component/checkbox'
import Dialog from '../../../component/dialog'
import ImageViewer from '../../../component/image-viewer'
import type { IntakeTask } from '../types'
import './IntakeMediaPreview.css'

type Props = {
  motionOrigin?: DOMRect
  intake: IntakeTask
  currentIndex: number | null
  selected: number[]
  disabled: boolean
  onNavigate: (index: number) => void
  onToggle: (index: number) => void
  onClose: () => void
}

export default function IntakeMediaPreview({ motionOrigin, intake, currentIndex, selected, disabled, onNavigate, onToggle, onClose }: Props) {
  return <MediaPreview motionOrigin={motionOrigin} currentIndex={currentIndex} selected={selected} disabled={disabled}
    onNavigate={onNavigate} onClose={onClose} onToggle={onToggle} selectionLabel="导入"
    canSelect={intake.status === 'staged' && !intake.review_decision}
    images={intake.media.map(media => ({
      id: media.media_index,
      number: media.media_index + 1,
      src: media.staging_path ? `/api/intakes/${intake.id}/media/${media.media_index}/preview` : undefined,
    }))} />
}

type MediaPreviewProps = Omit<Props, 'intake'> & {
  images: { id: number; number: number; src?: string; thumbnail?: string }[]
  selectionLabel: string
  canSelect: boolean
}

export function MediaPreview({ motionOrigin, images, currentIndex, selected, disabled, onNavigate, onToggle,
  onClose, selectionLabel, canSelect }: MediaPreviewProps) {
  const rootRef = useRef<HTMLDivElement>(null)
  const activeThumbnailRef = useRef<HTMLButtonElement>(null)
  const lastIndex = useRef(currentIndex)
  if (currentIndex !== null) lastIndex.current = currentIndex
  const position = images.findIndex((media) => media.id === lastIndex.current)
  const current = images[position]

  useEffect(() => {
    if (currentIndex !== null) activeThumbnailRef.current?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  }, [currentIndex])

  const move = (direction: number) => {
    const next = images[position + direction]
    if (next) onNavigate(next.id)
  }

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
      event.preventDefault()
      event.stopPropagation()
      move(event.key === 'ArrowLeft' ? -1 : 1)
    }
    if (event.key === 'Tab') {
      const controls = Array.from(rootRef.current?.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled), [tabindex="0"]') ?? [])
        .filter((control) => control.getClientRects().length > 0)
      const last = controls[controls.length - 1]
      const next = event.shiftKey && document.activeElement === controls[0] ? last
        : !event.shiftKey && document.activeElement === last ? controls[0] : null
      if (next) { event.preventDefault(); next.focus() }
    }
  }

  if (!current) return null

  return <div className="home__intake-preview" ref={rootRef} onKeyDown={handleKeyDown}>
    <Dialog motionOrigin={motionOrigin} open={currentIndex !== null} title={`图片预览 · ${position + 1} / ${images.length}`} size="lg" onClose={onClose}
      footer={<footer className="k-dialog__footer home__intake-preview-footer">
        <span className="home__intake-preview-count" aria-live="polite">已选 {selected.length} / {images.length} 张</span>
        <Button className="home__intake-preview-close" variant="neutral" onClick={onClose}>关闭</Button>
      </footer>}>
      <div className="home__intake-preview-layout">
        <div className="home__intake-preview-image">
          {current.src ? <ImageViewer key={current.src}
            src={current.src} previewSrc={current.thumbnail ?? current.src} alt={`第 ${current.number} 张大图`} />
            : <p>这张图片尚无预览</p>}
        </div>
        <div className="home__intake-preview-rail" role="group" aria-label={selectionLabel === '导入' ? '预览及选择导入图片' : '预览及选择图片'}>
          {images.map((media) => <div key={media.id}
            className={`home__intake-preview-row${canSelect ? '' : ' is-readonly'}`}>
            {canSelect ? <Checkbox className="home__intake-preview-selection"
              checked={selected.includes(media.id)} disabled={disabled}
              aria-label={`${selectionLabel}第 ${media.number} 张图片`} onChange={() => onToggle(media.id)} /> : null}
            <button type="button"
            ref={media.id === current.id ? activeThumbnailRef : undefined}
            className={`home__intake-preview-thumbnail ${media.id === current.id ? 'is-current' : ''}`}
            aria-label={`查看第 ${media.number} 张${selected.includes(media.id) ? '，已选择' : '，未选择'}`}
            aria-current={media.id === current.id ? 'true' : undefined}
            onClick={() => onNavigate(media.id)}>
            {media.src ? <img src={media.thumbnail ?? media.src} alt="" loading="lazy" /> : <span>暂无预览</span>}
            <span className="home__intake-preview-thumbnail-number">{media.number}</span>
            {!canSelect && selected.includes(media.id) ? <span className="home__intake-preview-thumbnail-selected" aria-hidden="true">✓</span> : null}
          </button>
          </div>)}
        </div>
      </div>
    </Dialog>
  </div>
}
