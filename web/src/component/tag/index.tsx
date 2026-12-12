import type { MouseEventHandler, ReactNode } from 'react'
import './style.css'

export type TagVariant = 'primary' | 'neutral'

type TagProps = {
  children: ReactNode
  variant?: TagVariant
  removeLabel?: string
  removable?: boolean
  disabled?: boolean
  onRemove?: () => void
  onContextMenu?: MouseEventHandler<HTMLSpanElement>
  className?: string
}

const Tag = ({
  children,
  variant = 'primary',
  removable = false,
  removeLabel = 'Remove tag',
  disabled = false,
  onRemove,
  onContextMenu,
  className
}: TagProps) => {
  return (
    <span
      onContextMenu={onContextMenu}
      className={`tag tag--${variant} ${disabled ? 'tag--disabled' : ''}${
        className ? ` ${className}` : ''
      }`}
    >
      <span className="tag__label">{children}</span>
      {removable ? (
        <button
          type="button"
          className="tag__remove"
          onClick={onRemove}
          disabled={disabled}
          aria-label={removeLabel}
        >
          <svg width="12" height="12" viewBox="0 0 16 16" fill="none" aria-hidden="true" focusable="false">
            <path d="m4 4 8 8M12 4l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
          </svg>
        </button>
      ) : null}
    </span>
  )
}

export default Tag
