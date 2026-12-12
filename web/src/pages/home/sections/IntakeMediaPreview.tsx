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
  const rootRef = useRef<HTMLDivElement>(null)
  const activeThumbnailRef = useRef<HTMLButtonElement>(null)
  const lastIndex = useRef(currentIndex)
  if (currentIndex !== null) lastIndex.current = currentIndex
  const position = intake.media.findIndex((media) => media.media_index === lastIndex.current)
  const current = intake.media[position]
  const canSelect = intake.status === 'staged' && !intake.review_decision

  useEffect(() => {
    if (currentIndex !== null) activeThumbnailRef.current?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  }, [currentIndex])

  const move = (direction: number) => {
    const next = intake.media[position + direction]
    if (next) onNavigate(next.media_index)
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

  const mediaSrc = `/api/intakes/${intake.id}/media/${current.media_index}/preview`
  return <div className="home__intake-preview" ref={rootRef} onKeyDown={handleKeyDown}>
    <Dialog motionOrigin={motionOrigin} open={currentIndex !== null} title={`图片预览 · ${position + 1} / ${intake.media.length}`} size="lg" onClose={onClose}
      footer={<footer className="k-dialog__footer home__intake-preview-footer">
        <span className="home__intake-preview-count" aria-live="polite">已选 {selected.length} / {intake.media.length} 张</span>
        <Button className="home__intake-preview-close" variant="neutral" onClick={onClose}>关闭</Button>
      </footer>}>
      <div className="home__intake-preview-layout">
        <div className="home__intake-preview-image">
          {current.staging_path ? <ImageViewer key={`${intake.id}:${current.media_index}`}
            src={mediaSrc} previewSrc={mediaSrc} alt={`第 ${current.media_index + 1} 张大图`} />
            : <p>这张图片尚无预览</p>}
        </div>
        <div className="home__intake-preview-rail" role="group" aria-label="预览及选择导入图片">
          {intake.media.map((media) => <div key={media.media_index}
            className={`home__intake-preview-row${canSelect ? '' : ' is-readonly'}`}>
            {canSelect ? <Checkbox className="home__intake-preview-selection"
              checked={selected.includes(media.media_index)} disabled={disabled}
              aria-label={`导入第 ${media.media_index + 1} 张图片`} onChange={() => onToggle(media.media_index)} /> : null}
            <button type="button"
            ref={media.media_index === current.media_index ? activeThumbnailRef : undefined}
            className={`home__intake-preview-thumbnail ${media.media_index === current.media_index ? 'is-current' : ''}`}
            aria-label={`查看第 ${media.media_index + 1} 张${selected.includes(media.media_index) ? '，已选择' : '，未选择'}`}
            aria-current={media.media_index === current.media_index ? 'true' : undefined}
            onClick={() => onNavigate(media.media_index)}>
            {media.staging_path ? <img src={`/api/intakes/${intake.id}/media/${media.media_index}/preview`} alt="" loading="lazy" /> : <span>暂无预览</span>}
            <span className="home__intake-preview-thumbnail-number">{media.media_index + 1}</span>
            {!canSelect && selected.includes(media.media_index) ? <span className="home__intake-preview-thumbnail-selected" aria-hidden="true">✓</span> : null}
          </button>
          </div>)}
        </div>
      </div>
    </Dialog>
  </div>
}
