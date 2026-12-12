import { createContext, useContext, useEffect, useRef, useState } from 'react'
import type { CSSProperties, MouseEvent as ReactMouseEvent, ReactNode } from 'react'
import { createPortal } from 'react-dom'
import './style.css'

type ContextMenuItemBase = {
  key: string
  hidden?: boolean
}

export type ContextMenuAction = ContextMenuItemBase & {
  label: string
  type?: 'item'
  icon?: ReactNode
  /** 仅展示快捷键提示；全局快捷键的注册与分发仍由调用方负责。 */
  shortcut?: string
  /** 将少量高频动作放入菜单顶部的横向快捷操作区。 */
  presentation?: 'quick'
  danger?: boolean
  disabled?: boolean
  children?: ContextMenuItem[]
  onClick?: () => void
}

export type ContextMenuSeparator = ContextMenuItemBase & {
  type: 'separator'
}

export type ContextMenuItem = ContextMenuAction | ContextMenuSeparator

type ContextMenuOpenOptions<T = unknown> = {
  items: ContextMenuItem[]
  data?: T
  anchorToTarget?: boolean
}

type ContextMenuState<T = unknown> = {
  open: boolean
  dialogOwner?: string
  x: number
  y: number
  data?: T
  items: ContextMenuItem[]
  anchor?: HTMLElement
}

type ContextMenuContextValue = {
  openMenu: <T = unknown>(event: MouseEvent | ReactMouseEvent, options: ContextMenuOpenOptions<T>) => void
  closeMenu: () => void
}

type SubmenuPlacement = 'left' | 'right'

type ContextMenuPanelProps = {
  items: ContextMenuItem[]
  path: string[]
  activePath: string[]
  submenuPlacements: Record<string, SubmenuPlacement>
  onOpenSubmenu: (path: string[], target: HTMLElement) => void
  onHighlightItem: (parentPath: string[]) => void
  onSelect: (item: ContextMenuAction, path: string[], target: HTMLElement) => void
}

const MENU_OFFSET = 6
const SUBMENU_ESTIMATED_WIDTH = 280

const ContextMenuContext = createContext<ContextMenuContextValue | null>(null)

const getViewportPosition = (
  x: number,
  y: number,
  width: number,
  height: number
): Pick<CSSProperties, 'left' | 'top'> => {
  const maxLeft = Math.max(MENU_OFFSET, window.innerWidth - width - MENU_OFFSET)
  const maxTop = Math.max(MENU_OFFSET, window.innerHeight - height - MENU_OFFSET)
  return {
    left: Math.min(x, maxLeft),
    top: Math.min(y, maxTop)
  }
}

const isAction = (item: ContextMenuItem): item is ContextMenuAction => item.type !== 'separator'

const getVisibleItems = (items: ContextMenuItem[]) => {
  const visibleItems = items.filter((item) => !item.hidden)

  return visibleItems.filter((item, index) => {
    if (item.type !== 'separator') return true
    const previous = visibleItems[index - 1]
    const next = visibleItems[index + 1]
    return Boolean(previous && next && previous.type !== 'separator' && next.type !== 'separator')
  })
}

const getVisibleChildren = (item: ContextMenuAction) => getVisibleItems(item.children ?? [])

const ContextMenuPanel = ({
  items,
  path,
  activePath,
  submenuPlacements,
  onOpenSubmenu,
  onHighlightItem,
  onSelect
}: ContextMenuPanelProps) => {
  const visibleItems = getVisibleItems(items)
  const quickActions = visibleItems.filter((item): item is ContextMenuAction => isAction(item) && item.presentation === 'quick')
  const standardItems = getVisibleItems(visibleItems.filter((item) => item.type === 'separator' || (isAction(item) && item.presentation !== 'quick')))

  const renderAction = (item: ContextMenuAction, presentation: 'quick' | 'standard') => {
    const itemPath = [...path, item.key]
    const itemPathKey = itemPath.join('/')
    const children = getVisibleChildren(item)
    const hasChildren = children.length > 0
    const submenuOpen = itemPath.every((pathSegment, index) => activePath[index] === pathSegment)
    const submenuPlacement = submenuPlacements[itemPathKey] ?? 'right'
    const itemClassName = [
      'k-context-menu__item',
      presentation === 'quick' ? 'k-context-menu__item--quick' : '',
      item.danger ? 'k-context-menu__item--danger' : '',
      hasChildren ? 'k-context-menu__item--submenu' : ''
    ].filter(Boolean).join(' ')

    const openSubmenu = (target: HTMLElement) => {
      if (!hasChildren || item.disabled) return
      onOpenSubmenu(itemPath, target)
    }

    return (
      <div
        key={itemPathKey}
        className={`k-context-menu__item-host ${presentation === 'quick' ? 'k-context-menu__item-host--quick' : ''}`}
        onPointerEnter={(event) => {
          if (hasChildren) {
            openSubmenu(event.currentTarget)
            return
          }
          onHighlightItem(path)
        }}
      >
        <button
          type="button"
          role="menuitem"
          className={itemClassName}
          disabled={item.disabled}
          aria-haspopup={hasChildren ? 'menu' : undefined}
          aria-expanded={hasChildren ? submenuOpen : undefined}
          onFocus={(event) => {
            if (hasChildren) {
              openSubmenu(event.currentTarget)
              return
            }
            onHighlightItem(path)
          }}
          onClick={(event) => onSelect(item, itemPath, event.currentTarget)}
        >
          <span className="k-context-menu__icon" aria-hidden="true">
            {item.icon ?? null}
          </span>
          <span className="k-context-menu__label">{item.label}</span>
          {presentation === 'standard' ? (
            <span className="k-context-menu__tail" aria-hidden="true">
              {item.shortcut ? <kbd className="k-context-menu__shortcut">{item.shortcut}</kbd> : null}
              {hasChildren ? <span className="k-context-menu__submenu-indicator">›</span> : null}
            </span>
          ) : null}
        </button>

        {hasChildren && submenuOpen ? (
          <div
            className={`k-context-menu__submenu k-context-menu__submenu--${submenuPlacement} ${presentation === 'quick' ? 'k-context-menu__submenu--quick' : ''}`}
            role="menu"
            aria-label={`${item.label} 子菜单`}
          >
            <ContextMenuPanel
              items={children}
              path={itemPath}
              activePath={activePath}
              submenuPlacements={submenuPlacements}
              onOpenSubmenu={onOpenSubmenu}
              onHighlightItem={onHighlightItem}
              onSelect={onSelect}
            />
          </div>
        ) : null}
      </div>
    )
  }

  return (
    <>
      {quickActions.length > 0 ? (
        <div className="k-context-menu__quick-actions" role="group" aria-label="常用操作">
          {quickActions.map((item) => renderAction(item, 'quick'))}
        </div>
      ) : null}

      {standardItems.length > 0 ? (
        <div className="k-context-menu__items">
          {standardItems.map((item) => {
            if (item.type === 'separator') {
              return <div key={item.key} className="k-context-menu__separator" aria-hidden="true" />
            }
            return renderAction(item, 'standard')
          })}
        </div>
      ) : null}
    </>
  )
}

const ContextMenuLayer = ({ state, onClose }: { state: ContextMenuState; onClose: () => void }) => {
  const menuRef = useRef<HTMLDivElement | null>(null)
  const [position, setPosition] = useState<Pick<CSSProperties, 'left' | 'top'>>({
    left: state.x,
    top: state.y
  })
  const [activePath, setActivePath] = useState<string[]>([])
  const [submenuPlacements, setSubmenuPlacements] = useState<Record<string, SubmenuPlacement>>({})

  useEffect(() => {
    const element = menuRef.current
    if (!element) return
    const rect = element.getBoundingClientRect()
    setPosition(getViewportPosition(state.x, state.y, rect.width, rect.height))
  }, [state.x, state.y, state.items])

  useEffect(() => {
    const element = menuRef.current
    const anchor = state.anchor
    if (!element || !anchor) return
    element.querySelector<HTMLButtonElement>('button:not(:disabled)')?.focus()
    return () => {
      if (anchor.isConnected && (element.contains(document.activeElement) || document.activeElement === document.body)) anchor.focus()
    }
  }, [state.anchor])

  const visibleItems = getVisibleItems(state.items)
  if (!visibleItems.length) return null

  const openSubmenu = (path: string[], target: HTMLElement) => {
    const pathKey = path.join('/')
    const rect = target.getBoundingClientRect()
    const rootRect = menuRef.current?.getBoundingClientRect()
    const submenuWidth = rootRect?.width ?? SUBMENU_ESTIMATED_WIDTH
    const rightOverflow = rect.right + MENU_OFFSET + submenuWidth - window.innerWidth
    let placement: SubmenuPlacement = 'right'

    if (rightOverflow > 0) {
      const canShiftRootLeft = Boolean(rootRect && rootRect.left - MENU_OFFSET >= rightOverflow)
      if (canShiftRootLeft) {
        setPosition((previous) => ({
          ...previous,
          left: Math.max(MENU_OFFSET, (typeof previous.left === 'number' ? previous.left : rootRect!.left) - rightOverflow)
        }))
      } else {
        placement = 'left'
      }
    }

    setActivePath(path)
    setSubmenuPlacements((previous) => previous[pathKey] === placement ? previous : { ...previous, [pathKey]: placement })
  }

  const selectItem = (item: ContextMenuAction, path: string[], target: HTMLElement) => {
    if (item.disabled) return
    if (getVisibleChildren(item).length > 0) {
      openSubmenu(path, target)
      return
    }
    item.onClick?.()
    onClose()
  }

  return createPortal(
    <div
      ref={menuRef}
      data-dialog-owner={state.dialogOwner}
      className={`k-context-menu ${state.anchor ? 'k-context-menu--compact' : ''}`}
      style={position}
      role="menu"
      onContextMenu={(event) => event.preventDefault()}
      onPointerDown={(event) => event.stopPropagation()}
      onMouseDown={(event) => event.stopPropagation()}
    >
      <ContextMenuPanel
        items={visibleItems}
        path={[]}
        activePath={activePath}
        submenuPlacements={submenuPlacements}
        onOpenSubmenu={openSubmenu}
        onHighlightItem={setActivePath}
        onSelect={selectItem}
      />
    </div>,
    document.body
  )
}

export const ContextMenuProvider = ({ children }: { children: ReactNode }) => {
  const [state, setState] = useState<ContextMenuState>({
    open: false,
    x: 0,
    y: 0,
    items: []
  })

  const closeMenu = () => {
    setState((prev) => {
      if (!prev.open) return prev
      return { ...prev, open: false, items: [] }
    })
  }

  const openMenu = <T = unknown,>(event: MouseEvent | ReactMouseEvent, options: ContextMenuOpenOptions<T>) => {
    event.preventDefault()
    event.stopPropagation()
    const anchor = options.anchorToTarget && event.currentTarget instanceof HTMLElement ? event.currentTarget : undefined
    const rect = anchor?.getBoundingClientRect()
    setState({
      open: true,
      anchor,
      dialogOwner: event.target instanceof Element
        ? event.target.closest<HTMLElement>('[data-dialog-owner], [data-dialog-id]')?.dataset.dialogOwner
          ?? event.target.closest<HTMLElement>('[data-dialog-id]')?.dataset.dialogId
        : undefined,
      x: rect ? rect.left : event.clientX + MENU_OFFSET,
      y: rect ? rect.bottom + MENU_OFFSET : event.clientY + MENU_OFFSET,
      items: options.items,
      data: options.data
    })
  }

  useEffect(() => {
    if (!state.open) return undefined

    const handlePointerDown = () => closeMenu()
    const handleScroll = () => closeMenu()
    const handleResize = () => closeMenu()
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault()
        event.stopImmediatePropagation()
        closeMenu()
      }
    }

    document.addEventListener('pointerdown', handlePointerDown)
    window.addEventListener('scroll', handleScroll, true)
    window.addEventListener('resize', handleResize)
    document.addEventListener('keydown', handleKeyDown, true)

    return () => {
      document.removeEventListener('pointerdown', handlePointerDown)
      window.removeEventListener('scroll', handleScroll, true)
      window.removeEventListener('resize', handleResize)
      document.removeEventListener('keydown', handleKeyDown, true)
    }
  }, [state.open])

  return (
    <ContextMenuContext.Provider value={{ openMenu, closeMenu }}>
      {children}
      {state.open ? <ContextMenuLayer state={state} onClose={closeMenu} /> : null}
    </ContextMenuContext.Provider>
  )
}

export const useContextMenu = () => {
  const context = useContext(ContextMenuContext)
  if (!context) {
    throw new Error('useContextMenu must be used within ContextMenuProvider.')
  }
  return context
}

export default useContextMenu
