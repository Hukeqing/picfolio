import type { CSSProperties, PointerEvent, SyntheticEvent } from 'react'
import { useCallback, useLayoutEffect, useRef, useState } from 'react'
import './style.css'

type ImageViewerProps = {
  src: string
  viewGroup?: number
  holdPreview?: boolean
  previewSrc?: string
  alt?: string
  className?: string
  style?: CSSProperties
}

type Size = {
  width: number
  height: number
}

type Point = {
  x: number
  y: number
}

type View = Point & { scale: number }

const ImageViewer = ({ src, previewSrc, viewGroup, holdPreview = false, alt = '', className = '', style }: ImageViewerProps) => {
  const containerRef = useRef<HTMLDivElement>(null)
  const imageRef = useRef<HTMLImageElement>(null)
  const [container, setContainer] = useState<Size>({ width: 0, height: 0 })
  const [image, setImage] = useState<Size & { src: string } | null>(null)
  const [failedSrc, setFailedSrc] = useState<string | null>(null)
  const [manual, setManual] = useState<View | null>(null)
  const [animateZoom, setAnimateZoom] = useState(false)
  const drag = useRef<{ id: number; start: Point; origin: View } | null>(null)

  useLayoutEffect(() => {
    const node = containerRef.current
    if (!node) return
    const observer = new ResizeObserver(([entry]) => {
      setContainer({ width: entry.contentRect.width, height: entry.contentRect.height })
    })
    observer.observe(node)
    return () => observer.disconnect()
  }, [])

  const lastImage = useRef<{ group?: number; width: number; height: number } | null>(null)
  useLayoutEffect(() => {
    if (viewGroup === undefined || lastImage.current?.group !== viewGroup) {
      setManual(null)
      lastImage.current = null
    }
    setAnimateZoom(false)
    setImage(null)
    setFailedSrc(null)
    drag.current = null
  }, [src])

  const ready = !holdPreview && image?.src === src && container.width > 0 && container.height > 0
  const fitScale = ready ? Math.min(container.width / image.width, container.height / image.height) : 1
  const centered = (scale: number): View => ({
    scale,
    x: (container.width - (image?.width ?? 0) * scale) / 2,
    y: (container.height - (image?.height ?? 0) * scale) / 2
  })
  const view = manual ?? centered(fitScale)
  const latest = useRef(view)
  useLayoutEffect(() => { latest.current = view }, [view])

  // A drag or wheel gesture can interrupt a button zoom between animation frames.
  const takeControl = useCallback(() => {
    const node = imageRef.current
    if (animateZoom && node) {
      const matrix = new DOMMatrixReadOnly(getComputedStyle(node).transform)
      latest.current = { scale: matrix.a, x: matrix.e, y: matrix.f }
      setAnimateZoom(false)
    }
    return latest.current
  }, [animateZoom])

  const zoomAt = useCallback((from: View, factor: number, anchor: Point) => {
    const minScale = Math.min(fitScale, Math.max(0.05, fitScale * 0.2))
    const maxScale = Math.max(2, fitScale * 8)
    const scale = Math.min(maxScale, Math.max(minScale, from.scale * factor))
    const ratio = scale / from.scale
    const next = {
      scale,
      x: anchor.x - (anchor.x - from.x) * ratio,
      y: anchor.y - (anchor.y - from.y) * ratio
    }
    latest.current = next
    setManual(next)
  }, [fitScale])

  useLayoutEffect(() => {
    const node = containerRef.current
    if (!node || !ready) return
    const wheel = (event: WheelEvent) => {
      event.preventDefault()
      const rect = node.getBoundingClientRect()
      zoomAt(takeControl(), Math.exp(-event.deltaY * 0.002), { x: event.clientX - rect.left, y: event.clientY - rect.top })
    }
    node.addEventListener('wheel', wheel, { passive: false })
    return () => node.removeEventListener('wheel', wheel)
  }, [ready, takeControl, zoomAt])

  const handlePointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (!ready || event.button !== 0 || drag.current) return
    event.preventDefault()
    const origin = takeControl()
    setManual(origin)
    drag.current = { id: event.pointerId, start: { x: event.clientX, y: event.clientY }, origin }
    event.currentTarget.setPointerCapture(event.pointerId)
  }

  const handlePointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const gesture = drag.current
    if (!gesture || gesture.id !== event.pointerId) return
    const next = {
      ...gesture.origin,
      x: gesture.origin.x + event.clientX - gesture.start.x,
      y: gesture.origin.y + event.clientY - gesture.start.y
    }
    latest.current = next
    setManual(next)
  }

  const endDrag = (event: PointerEvent<HTMLDivElement>) => {
    if (drag.current?.id === event.pointerId) drag.current = null
  }

  const handleImageLoad = async (event: SyntheticEvent<HTMLImageElement>) => {
    const node = event.currentTarget
    try {
      await node.decode()
    } catch {
      // Some formats can render after load even when decode() rejects.
    }
    if (imageRef.current !== node) return
    const { naturalWidth: width, naturalHeight: height } = node
    if (!width || !height) return
    const previous = lastImage.current
    if (previous?.width !== width || previous.height !== height) setManual(null)
    lastImage.current = { group: viewGroup, width, height }
    setImage({ src, width, height })
  }

  // Keep the thumbnail aligned with the zoomed original while it decodes.
  const previewStyle: CSSProperties | undefined = manual && viewGroup !== undefined && lastImage.current?.group === viewGroup
    ? {
        width: lastImage.current.width * manual.scale,
        height: lastImage.current.height * manual.scale,
        transform: `translate(${manual.x}px, ${manual.y}px)`,
        maxWidth: 'none'
      }
    : undefined

  const zoomByButton = (factor: number) => {
    setAnimateZoom(true)
    zoomAt(latest.current, factor, { x: container.width / 2, y: container.height / 2 })
  }

  return (
    <div className={`image-viewer ${className}`} style={style}>
      <div className="image-viewer__toolbar">
        <button
          type="button"
          className="image-viewer__control"
          disabled={!ready}
          onClick={() => { setAnimateZoom(true); setManual(centered(1)) }}
          title="Zoom to 1:1"
          aria-label="Zoom to 1:1"
        >
          1:1
        </button>
        <button
          type="button"
          className="image-viewer__control"
          disabled={!ready}
          onClick={() => { setAnimateZoom(true); setManual(null) }}
          title="Reset to fit"
          aria-label="Reset to fit"
        >
          Fit
        </button>
        <button
          type="button"
          className="image-viewer__control"
          disabled={!ready}
          onClick={() => zoomByButton(1.2)}
          title="Zoom in"
          aria-label="Zoom in"
        >
          +
        </button>
        <button
          type="button"
          className="image-viewer__control"
          disabled={!ready}
          onClick={() => zoomByButton(1 / 1.2)}
          title="Zoom out"
          aria-label="Zoom out"
        >
          −
        </button>
      </div>
      <div
        ref={containerRef}
        className="image-viewer__viewport"
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onLostPointerCapture={endDrag}
      >
        {previewSrc && previewSrc !== src && (
          <img className="image-viewer__preview" style={previewStyle} data-covered={ready || undefined} src={previewSrc} alt="" draggable={false} />
        )}
        <img
          key={src}
          ref={imageRef}
          className="image-viewer__image"
          data-cached-preview={previewSrc === src || undefined}
          data-visible={ready || (failedSrc === src && !previewSrc) || undefined}
          data-zooming={animateZoom || undefined}
          onTransitionEnd={(event) => { if (event.propertyName === 'transform') setAnimateZoom(false) }}
          src={src}
          alt={alt}
          draggable={false}
          onLoad={handleImageLoad}
          onError={() => setFailedSrc(src)}
          style={{ transform: ready ? `translate(${view.x}px, ${view.y}px) scale(${view.scale})` : undefined }}
        />
      </div>
    </div>
  )
}

export default ImageViewer
