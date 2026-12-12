import { DialogScopeContext } from '../dialog/scope'
import { useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import type { CSSProperties } from 'react'
import type { MouseEvent as ReactMouseEvent } from 'react'
import { buildSearchTexts, normalizeSearchText } from '../../utils/search'
import './style.css'

export type SelectFieldOption = {
  key: string
  label: string
  badge?: string
  searchKeywords?: string[]
  children?: SelectFieldOption[]
}

export type SelectFieldMode = 'single' | 'multiple'
export type SelectFieldValue = string | string[]

type SelectFieldProps = {
  options: SelectFieldOption[]
  value: SelectFieldValue
  onChange: (next: SelectFieldValue) => void
  mode?: SelectFieldMode
  placeholder?: string
  searchPlaceholder?: string
  fitOptions?: boolean
  leftText?: string
  disabled?: boolean
  onCreate?: (name: string) => Promise<string | null>
  forcedSelectedKeys?: string[]
  forcedUnselectedKeys?: string[]
}

type FilterResult = {
  items: SelectFieldOption[]
  autoExpandedKeys: string[]
}

type VisibleOption = {
  option: SelectFieldOption
  level: number
}

const SearchIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <circle cx="7" cy="7" r="4.25" stroke="currentColor" strokeWidth="1.25" />
    <path d="M10.25 10.25 13 13" stroke="currentColor" strokeWidth="1.25" strokeLinecap="round" />
  </svg>
)

const buildOptionSearchTexts = (option: SelectFieldOption): string[] => {
  return buildSearchTexts([option.label, ...(option.searchKeywords ?? [])])
}

const flattenChildrenKeys = (options: SelectFieldOption[]): string[] => {
  const result: string[] = []

  const walk = (list: SelectFieldOption[]) => {
    for (const item of list) {
      result.push(item.key)
      if (item.children?.length) walk(item.children)
    }
  }

  walk(options)
  return result
}

const filterOptionsByKeyword = (options: SelectFieldOption[], keyword: string): FilterResult => {
  if (!keyword) return { items: options, autoExpandedKeys: [] }

  const nextItems: SelectFieldOption[] = []
  const autoExpanded = new Set<string>()

  for (const option of options) {
    const selfMatched = buildOptionSearchTexts(option).some((text) => text.includes(keyword))
    const childResult = option.children?.length ? filterOptionsByKeyword(option.children, keyword) : { items: [], autoExpandedKeys: [] }
    const childMatched = childResult.items.length > 0

    if (!selfMatched && !childMatched) continue

    if (childMatched) {
      autoExpanded.add(option.key)
      for (const key of childResult.autoExpandedKeys) autoExpanded.add(key)
    }

    nextItems.push({
      ...option,
      children: childMatched ? childResult.items : undefined
    })
  }

  return { items: nextItems, autoExpandedKeys: Array.from(autoExpanded) }
}

const buildParentMap = (options: SelectFieldOption[]): Map<string, string[]> => {
  const map = new Map<string, string[]>()

  const walk = (list: SelectFieldOption[], parents: string[]) => {
    for (const item of list) {
      map.set(item.key, parents)
      if (item.children?.length) walk(item.children, [...parents, item.key])
    }
  }

  walk(options, [])
  return map
}

const flattenVisibleOptions = (options: SelectFieldOption[], expandedKeys: Set<string>, level = 0): VisibleOption[] => {
  const result: VisibleOption[] = []

  for (const option of options) {
    result.push({ option, level })
    if (option.children?.length && expandedKeys.has(option.key)) {
      result.push(...flattenVisibleOptions(option.children, expandedKeys, level + 1))
    }
  }

  return result
}

const SelectField = ({
  options,
  value,
  onChange,
  mode = 'multiple',
  placeholder = 'Please select',
  searchPlaceholder = '搜索选项',
  fitOptions = false,
  leftText,
  disabled = false,
  onCreate,
  forcedSelectedKeys = [],
  forcedUnselectedKeys = []
}: SelectFieldProps) => {
  const dialogOwner = useContext(DialogScopeContext)
  const [open, setOpen] = useState(false)
  const creatingRef = useRef(false)
  const [creating, setCreating] = useState(false)
  const [expandedKeys, setExpandedKeys] = useState<string[]>([])
  const [searchText, setSearchText] = useState('')
  const [panelStyle, setPanelStyle] = useState<CSSProperties>({})
  const [activeKey, setActiveKey] = useState<string | null>(null)
  const rootRef = useRef<HTMLDivElement | null>(null)
  const panelRef = useRef<HTMLDivElement | null>(null)
  const searchInputRef = useRef<HTMLInputElement | null>(null)
  const rowRefs = useRef<Record<string, HTMLDivElement | null>>({})
  const previousSingleValueRef = useRef<string | undefined | null>(null)
  const selectedValues = useMemo(() => {
    const baseValues = Array.isArray(value) ? value : value ? [value] : []
    if (mode !== 'multiple') return baseValues.filter((key) => !forcedUnselectedKeys.includes(key))

    const forcedUnselectedSet = new Set(forcedUnselectedKeys)
    const filtered = baseValues.filter((key) => !forcedUnselectedSet.has(key))
    const merged = new Set(filtered)
    for (const key of forcedSelectedKeys) merged.add(key)
    return Array.from(merged)
  }, [forcedSelectedKeys, forcedUnselectedKeys, mode, value])
  const selectedSet = useMemo(() => new Set(selectedValues), [selectedValues])
  useEffect(() => {
    const nextValue = mode === 'single' ? selectedValues[0] : undefined
    const valueChanged = previousSingleValueRef.current !== null && previousSingleValueRef.current !== nextValue
    previousSingleValueRef.current = nextValue
    if (mode === 'single' && open && valueChanged) {
      setOpen(false)
      setSearchText('')
      setActiveKey(null)
    }
  }, [mode, open, selectedValues])
  const searchKeyword = normalizeSearchText(searchText)
  const parentMap = useMemo(() => buildParentMap(options), [options])
  const forcedSelectedSet = useMemo(() => new Set(forcedSelectedKeys), [forcedSelectedKeys])
  const forcedUnselectedSet = useMemo(() => new Set(forcedUnselectedKeys), [forcedUnselectedKeys])

  const childrenMap = useMemo(() => {
    const map = new Map<string, SelectFieldOption[]>()
    const walk = (list: SelectFieldOption[]) => {
      for (const item of list) {
        if (item.children?.length) {
          map.set(item.key, item.children)
          walk(item.children)
        }
      }
    }
    walk(options)
    return map
  }, [options])

  const filteredResult = useMemo(
    () => filterOptionsByKeyword(options, searchKeyword),
    [options, searchKeyword]
  )

  const effectiveExpandedKeys = useMemo(() => {
    if (!searchKeyword) return expandedKeys
    return Array.from(new Set([...expandedKeys, ...filteredResult.autoExpandedKeys]))
  }, [expandedKeys, filteredResult.autoExpandedKeys, searchKeyword])

  const visibleOptions = useMemo(
    () => flattenVisibleOptions(filteredResult.items, new Set(effectiveExpandedKeys)),
    [effectiveExpandedKeys, filteredResult.items]
  )

  const selectedParentKeys = useMemo(() => {
    const keys = new Set<string>()
    for (const key of selectedValues) {
      const parents = parentMap.get(key) ?? []
      for (const parent of parents) keys.add(parent)
    }
    return Array.from(keys)
  }, [parentMap, selectedValues])

  useEffect(() => {
    if (!open) {
      setActiveKey(null)
      return
    }

    if (!visibleOptions.length) {
      setActiveKey(null)
      return
    }

    if (activeKey && visibleOptions.some(({ option }) => option.key === activeKey)) return

    const nextKey = visibleOptions.find(({ option }) => !selectedSet.has(option.key) || mode === 'single')?.option.key
      ?? visibleOptions[0]?.option.key
      ?? null
    setActiveKey(nextKey)
  }, [activeKey, mode, open, selectedSet, visibleOptions])

  const updatePanelPosition = useCallback(() => {
    const root = rootRef.current
    if (!root) return

    const rect = root.getBoundingClientRect()
    const gap = 8
    const viewportPadding = 12
    const availableBelow = window.innerHeight - rect.bottom - gap - viewportPadding
    const availableAbove = rect.top - gap - viewportPadding
    const shouldOpenAbove = availableBelow < 180 && availableAbove > availableBelow
    const availableHeight = shouldOpenAbove ? availableAbove : availableBelow
    const maxHeight = Math.max(160, Math.min(320, availableHeight))
    let width = rect.width
    if (fitOptions) {
      const canvas = document.createElement('canvas')
      const context = canvas.getContext('2d')
      if (context) {
        const option = panelRef.current?.querySelector<HTMLElement>('.select-field__option')
        const font = window.getComputedStyle(option ?? root)
        context.font = `${font.fontWeight} ${font.fontSize} ${font.fontFamily}`
        const measure = (items: SelectFieldOption[], depth = 0): number => items.reduce((max, item) =>
          Math.max(max, context.measureText(item.label).width + 112 + depth * 20, item.children ? measure(item.children, depth + 1) : 0), 0)
        width = Math.max(width, Math.ceil(measure(options)))
      }
      width = Math.min(width, Math.max(0, window.innerWidth - viewportPadding * 2))
    }
    const left = fitOptions ? Math.max(viewportPadding, Math.min(rect.left, window.innerWidth - viewportPadding - width)) : rect.left

    setPanelStyle({
      position: 'fixed',
      left,
      right: 'auto',
      top: shouldOpenAbove ? rect.top - gap - maxHeight : rect.bottom + gap,
      width,
      maxHeight,
      marginTop: 0,
      zIndex: 1200
    })
  }, [fitOptions, options])

  useEffect(() => {
    if (!open) return

    const handlePointerDown = (event: MouseEvent) => {
      if (!rootRef.current) return
      const target = event.target
      if (!(target instanceof Node)) return
      if (rootRef.current.contains(target)) return
      if (panelRef.current?.contains(target)) return
      setOpen(false)
      setSearchText('')
    }

    document.addEventListener('pointerdown', handlePointerDown)
    return () => document.removeEventListener('pointerdown', handlePointerDown)
  }, [open])

  useEffect(() => {
    if (!open) return

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      const activeElement = document.activeElement
      if (!activeElement) return
      if (rootRef.current?.contains(activeElement) || panelRef.current?.contains(activeElement)) {
        event.preventDefault()
        event.stopPropagation()
        setOpen(false)
        setSearchText('')
        setActiveKey(null)
      }
    }

    document.addEventListener('keydown', handleKeyDown, true)
    return () => document.removeEventListener('keydown', handleKeyDown, true)
  }, [open])

  useEffect(() => {
    if (!open) return

    const input = searchInputRef.current
    if (!input) return undefined

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      event.preventDefault()
      event.stopPropagation()
      setOpen(false)
      setSearchText('')
      setActiveKey(null)
    }

    input.addEventListener('keydown', handleKeyDown)
    return () => input.removeEventListener('keydown', handleKeyDown)
  }, [open])

  useLayoutEffect(() => {
    if (!open) return

    updatePanelPosition()
    const observer = new ResizeObserver(updatePanelPosition)
    if (rootRef.current) observer.observe(rootRef.current)
    window.addEventListener('resize', updatePanelPosition)
    window.addEventListener('scroll', updatePanelPosition, true)

    return () => {
      observer.disconnect()
      window.removeEventListener('resize', updatePanelPosition)
      window.removeEventListener('scroll', updatePanelPosition, true)
    }
  }, [open, updatePanelPosition])

  useEffect(() => {
    if (!open) return
    const panel = panelRef.current
    const frame = window.requestAnimationFrame(() => searchInputRef.current?.focus())
    return () => {
      window.cancelAnimationFrame(frame)
      if (rootRef.current?.isConnected && (panel?.contains(document.activeElement) || document.activeElement === document.body)) {
        rootRef.current.querySelector<HTMLElement>('.select-field__trigger')?.focus({ preventScroll: true })
      }
    }
  }, [open])

  const normalizeMultipleSelection = (next: string[]): string[] => {
    const deduped = Array.from(new Set(next.filter((key) => !forcedUnselectedSet.has(key))))
    for (const key of forcedSelectedKeys) {
      if (!deduped.includes(key)) deduped.push(key)
    }
    return deduped
  }

  const toggleSelected = (key: string) => {
    if (disabled || creating) return
    if (mode === 'single') {
      if (forcedUnselectedSet.has(key)) return
      onChange(selectedSet.has(key) ? '' : key)
      setOpen(false)
      setSearchText('')
      return
    }

    if (forcedSelectedSet.has(key) || forcedUnselectedSet.has(key)) return

    if (selectedSet.has(key)) {
      onChange(normalizeMultipleSelection(selectedValues.filter((item) => item !== key)))
      setSearchText('')
      return
    }
    onChange(normalizeMultipleSelection([...selectedValues, key]))
    setSearchText('')
  }

  const toggleExpanded = (key: string) => {
    setExpandedKeys((prev) => (prev.includes(key) ? prev.filter((item) => item !== key) : [...prev, key]))
  }

  const moveActiveKey = (delta: number) => {
    if (!visibleOptions.length) return

    const currentIndex = activeKey ? visibleOptions.findIndex(({ option }) => option.key === activeKey) : -1
    const nextIndex = currentIndex < 0
      ? 0
      : Math.max(0, Math.min(visibleOptions.length - 1, currentIndex + delta))
    const nextKey = visibleOptions[nextIndex]?.option.key ?? null
    setActiveKey(nextKey)

    if (nextKey) {
      window.requestAnimationFrame(() => {
        rowRefs.current[nextKey]?.scrollIntoView({ block: 'nearest' })
      })
    }
  }

  const commitActiveKey = () => {
    if (!activeKey) return
    toggleSelected(activeKey)
  }

  const selectChildren = (children: SelectFieldOption[]) => {
    if (disabled || creating) return
    if (mode === 'single') return
    const childKeys = flattenChildrenKeys(children)
    if (!childKeys.length) return
    const merged = new Set(selectedValues)
    for (const key of childKeys) {
      if (forcedUnselectedSet.has(key)) continue
      merged.add(key)
    }
    onChange(normalizeMultipleSelection(Array.from(merged)))
  }

  const selectedOptions = useMemo(() => {
    const labels: SelectFieldOption[] = []
    const walk = (list: SelectFieldOption[]) => {
      for (const item of list) {
        if (selectedSet.has(item.key)) labels.push(item)
        if (item.children?.length) walk(item.children)
      }
    }
    walk(options)
    return labels
  }, [options, selectedSet])

  const selectedSingleLabel = mode === 'single' ? selectedOptions[0]?.label : undefined
  const hasExactOption = (items: SelectFieldOption[]): boolean => items.some((item) =>
    item.label.trim() === searchText.trim() || item.searchKeywords?.some((keyword) => keyword.trim() === searchText.trim()) || hasExactOption(item.children ?? []))
  const canCreate = Boolean(onCreate && searchText.trim() && !hasExactOption(options))
  const createOption = async () => {
    if (!onCreate || !canCreate || disabled || creatingRef.current) return
    creatingRef.current = true
    setCreating(true)
    try {
      const key = await onCreate(searchText.trim())
      if (!key) return
      onChange(mode === 'multiple' ? normalizeMultipleSelection([...selectedValues, key]) : key)
      setSearchText('')
      if (mode === 'single') setOpen(false)
      else window.requestAnimationFrame(() => searchInputRef.current?.focus())
    } finally {
      creatingRef.current = false
      setCreating(false)
    }
  }

  const renderOptions = (list: SelectFieldOption[], level: number): JSX.Element => {
    return (
      <ul className={`select-field__list ${level > 0 ? 'select-field__list--nested' : ''}`}>
        {list.map((option) => {
          const originalChildren = childrenMap.get(option.key) ?? []
          const hasChildren = originalChildren.length > 0
          const hasVisibleChildren = Boolean(option.children?.length)
          const expanded = effectiveExpandedKeys.includes(option.key)
          const childKeys = hasChildren ? flattenChildrenKeys(originalChildren) : []
          const selectedChildrenCount = childKeys.filter((key) => selectedSet.has(key)).length
          const forcedSelected = mode === 'multiple' && forcedSelectedSet.has(option.key)
          const forcedUnselected = forcedUnselectedSet.has(option.key)
          const optionLocked = forcedSelected || forcedUnselected

          return (
            <li key={option.key} className="select-field__node">
              <div
                ref={(element) => {
                  rowRefs.current[option.key] = element
                }}
                className={`select-field__row ${selectedSet.has(option.key) ? 'is-selected' : ''} ${optionLocked ? 'is-locked' : ''} ${activeKey === option.key ? 'is-active' : ''} ${mode === 'single' ? 'select-field__row--single' : ''}`}
              >
                <button
                  type="button"
                  className="select-field__option"
                  disabled={optionLocked || disabled || creating}
                  onClick={(event) => {
                    event.stopPropagation()
                    toggleSelected(option.key)
                    if (mode === 'single') {
                      window.setTimeout(() => {
                        setOpen(false)
                        setSearchText('')
                        setActiveKey(null)
                      }, 0)
                    }
                  }}
                  onMouseEnter={() => setActiveKey(option.key)}
                >
                  <span className="select-field__check" aria-hidden="true">
                    {selectedSet.has(option.key) ? '✓' : ''}
                  </span>
                  <span>{option.badge ? <small className="select-field__badge">{option.badge}</small> : null}{option.label}</span>
                </button>

                {hasChildren && mode === 'multiple' ? (
                  <button
                    type="button"
                    className="select-field__child-action"
                    onClick={(event: ReactMouseEvent<HTMLButtonElement>) => {
                      event.stopPropagation()
                      selectChildren(originalChildren)
                    }}
                  >
                    选中子项
                    <span className="select-field__child-count">{selectedChildrenCount}/{childKeys.length}</span>
                  </button>
                ) : null}

                {hasVisibleChildren ? (
                  <button
                    type="button"
                    className={`select-field__expand ${expanded ? 'is-open' : ''}`}
                    onClick={(event: ReactMouseEvent<HTMLButtonElement>) => {
                      event.stopPropagation()
                      toggleExpanded(option.key)
                    }}
                    aria-label={expanded ? 'Collapse children' : 'Expand children'}
                  >
                    <span className="select-field__expand-label">{expanded ? '收起' : '展开'}</span>
                    <span className="select-field__expand-icon" aria-hidden="true">▾</span>
                  </button>
                ) : null}
              </div>

              {hasVisibleChildren && expanded ? renderOptions(option.children ?? [], level + 1) : null}
            </li>
          )
        })}
      </ul>
    )
  }

  const panelClassName = `select-field__panel ${mode === 'single' ? 'select-field__panel--single' : ''}`
  const showMultiTags = mode === 'multiple' && selectedOptions.length > 0
  const panel = open ? createPortal(
    <div
      ref={panelRef}
      data-dialog-owner={dialogOwner ?? undefined}
      className={panelClassName}
      style={panelStyle}
    >
      <div className="select-field__panel-header">
        <div className="select-field__panel-search-shell">
          <span className="select-field__panel-search-icon" aria-hidden="true">
            <SearchIcon />
          </span>
          <input
            ref={searchInputRef}
            type="text"
            className="select-field__panel-search"
            disabled={disabled || creating}
            aria-label={searchPlaceholder}
            value={searchText}
            placeholder={searchPlaceholder}
            onChange={(event) => setSearchText(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'ArrowDown') {
                event.preventDefault()
                moveActiveKey(1)
              }
              if (event.key === 'ArrowUp') {
                event.preventDefault()
                moveActiveKey(-1)
              }
              if (event.key === 'Enter') {
                if (event.nativeEvent.isComposing) return
                event.preventDefault()
                if (canCreate && !visibleOptions.length) void createOption()
                else commitActiveKey()
              }
            }}
          />
        </div>
      </div>
      {canCreate ? <button type="button" className="select-field__create" disabled={disabled || creating}
        onClick={() => void createOption()}>{creating ? '正在新建…' : `＋ 新建并选中「${searchText.trim()}」`}</button> : null}
      <div className="select-field__panel-body">
        {filteredResult.items.length ? (
          renderOptions(filteredResult.items, 0)
        ) : (
          <p className="select-field__empty">没有匹配项</p>
        )}
      </div>
    </div>,
    document.body
  ) : null

  return (
    <div ref={rootRef} className={`select-field ${disabled ? 'select-field--disabled' : ''}`} aria-disabled={disabled}>
      <div
        role="button"
        tabIndex={disabled ? -1 : 0}
        aria-expanded={open}
        aria-label={leftText || placeholder}
        onKeyDown={(event) => {
          if (event.target !== event.currentTarget || disabled || creating || !['Enter', ' '].includes(event.key)) return
          event.preventDefault()
          event.stopPropagation()
          setOpen(!open)
          setExpandedKeys(selectedParentKeys)
        }}
        className={`select-field__trigger ${open ? 'is-open' : ''}`}
        onClick={() => {
          if (disabled || creating) return
          if (open) {
            setOpen(false)
            setSearchText('')
            setActiveKey(null)
            return
          }
          setOpen(true)
          setExpandedKeys(selectedParentKeys)
          setSearchText('')
        }}
      >
        {leftText ? <span className="select-field__addon">{leftText}</span> : null}
        {showMultiTags ? (
          <span className="select-field__trigger-tags">
            <span className="select-field__trigger-chip-list">
              {selectedOptions.map((option) => (
                <span key={option.key} className="select-field__trigger-tag">
                  <span className="select-field__trigger-tag-label">{option.badge ? <small className="select-field__badge">{option.badge}</small> : null}{option.label}</span>
                  <button type="button" className="select-field__trigger-tag-remove"
                    aria-label={`移除标签：${option.label}`}
                    disabled={disabled || creating || forcedSelectedSet.has(option.key)}
                    onClick={(event) => {
                      event.stopPropagation()
                      toggleSelected(option.key)
                      rootRef.current?.querySelector<HTMLElement>('.select-field__trigger')?.focus({ preventScroll: true })
                    }}>
                    <svg width="12" height="12" viewBox="0 0 16 16" fill="none" aria-hidden="true" focusable="false">
                      <path d="m4 4 8 8M12 4l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
                    </svg>
                  </button>
                </span>
              ))}
            </span>
          </span>
        ) : selectedSingleLabel ? (
          <span className="select-field__trigger-value">{selectedSingleLabel}</span>
        ) : (
          <span className="select-field__trigger-placeholder">{placeholder}</span>
        )}
        <span className={`select-field__trigger-arrow ${open ? 'is-open' : ''}`} aria-hidden="true">▾</span>
        <span className="select-field__line" aria-hidden="true" />
      </div>

      {panel}
    </div>
  )
}

export default SelectField
