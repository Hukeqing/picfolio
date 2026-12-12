import type { CSSProperties, KeyboardEvent, MouseEvent, ReactNode } from 'react'

type Props = {
  className: string
  style?: CSSProperties
  onClick: (event: MouseEvent<HTMLElement>) => void
  onDoubleClick: (event: MouseEvent<HTMLElement>) => void
  onContextMenu: (event: MouseEvent<HTMLElement>) => void
  onKeyDown: (event: KeyboardEvent<HTMLElement>) => void
  children: ReactNode
}

const PictureCard = ({ className, style, onClick, onDoubleClick, onContextMenu, onKeyDown, children }: Props) => (
  <article
    className={className}
    style={style}
    role="button"
    tabIndex={0}
    onClick={onClick}
    onDoubleClick={onDoubleClick}
    onContextMenu={onContextMenu}
    onKeyDown={onKeyDown}
  >
    {children}
  </article>
)

export default PictureCard
