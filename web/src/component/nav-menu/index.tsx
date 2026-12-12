import { useEffect, useMemo, useState } from 'react'
import type { ReactNode } from 'react'
import './style.css'

export type NavMenuItem = {
  key: string
  label: string
  icon?: ReactNode
  children?: NavMenuItem[]
}

type NavMenuProps = {
  items: NavMenuItem[]
  activeKey?: string
  onSelect: (key: string) => void
}

const findParentKeys = (
  items: NavMenuItem[],
  targetKey: string,
  parents: string[] = []
): string[] | null => {
  for (const item of items) {
    if (item.key === targetKey) return parents
    if (!item.children?.length) continue
    const found = findParentKeys(item.children, targetKey, [...parents, item.key])
    if (found) return found
  }
  return null
}

const NavMenu = ({ items, activeKey, onSelect }: NavMenuProps) => {
  const [openKeys, setOpenKeys] = useState<string[]>([])

  const activeParents = useMemo(
    () => (activeKey ? findParentKeys(items, activeKey) ?? [] : []),
    [activeKey, items]
  )

  useEffect(() => {
    if (!activeParents.length) return
    setOpenKeys((prev) => Array.from(new Set([...prev, ...activeParents])))
  }, [activeParents])

  const toggleGroup = (key: string) => {
    setOpenKeys((prev) => (prev.includes(key) ? prev.filter((it) => it !== key) : [...prev, key]))
  }

  const renderItems = (list: NavMenuItem[], level: number): JSX.Element => {
    return (
      <ul className={`nav-menu__list nav-menu__list--level-${level}`}>
        {list.map((item) => {
          const hasChildren = Boolean(item.children?.length)
          const isOpen = openKeys.includes(item.key)
          const isActive = activeKey === item.key
          const isActiveParent = activeParents.includes(item.key)

          return (
            <li key={item.key} className="nav-menu__node">
              <button
                type="button"
                aria-expanded={hasChildren ? isOpen : undefined}
                aria-current={isActive ? 'page' : undefined}
                className={`nav-menu__button ${isActive ? 'nav-menu__button--active' : ''} ${isActiveParent ? 'nav-menu__button--parent-active' : ''}`}
                onClick={() => {
                  if (hasChildren) {
                    toggleGroup(item.key)
                    return
                  }
                  onSelect(item.key)
                }}
              >
                <span className="nav-menu__icon" aria-hidden="true">{item.icon ?? <span className="nav-menu__indent" />}</span>
                <span>{item.label}</span>
                {hasChildren ? <span className={`nav-menu__arrow ${isOpen ? 'is-open' : ''}`}>▾</span> : null}
              </button>

              {hasChildren && isOpen ? renderItems(item.children ?? [], level + 1) : null}
            </li>
          )
        })}
      </ul>
    )
  }

  return <nav className="nav-menu">{renderItems(items, 0)}</nav>
}

export default NavMenu
