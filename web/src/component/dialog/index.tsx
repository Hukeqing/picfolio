import { createContext, useContext, useId, useLayoutEffect, useRef, useState } from 'react'
import { DialogScopeContext } from './scope'
import type { CSSProperties, ReactNode } from 'react'
import Button from '../button'
import './style.css'

export type DialogAction = {
  key: string
  label: string
  variant?: 'primary' | 'neutral' | 'danger'
  status?: 'normal' | 'loading' | 'disabled'
  onClick?: () => void
}

export type DialogSize = 'sm' | 'md' | 'lg' | 'xl'

type DialogProps = {
  motionOrigin?: DOMRect
  open: boolean
  title: string
  description?: string
  children?: ReactNode
  actions?: DialogAction[]
  footer?: ReactNode
  onExited?: () => void
  onClose?: () => void
  closeOnOverlay?: boolean
  closeOnEsc?: boolean
  size?: DialogSize
}

const DialogClosingContext = createContext(false)
const dialogStack: HTMLElement[] = []
const focusableSelector = 'button,input:not([type="hidden"]),select,textarea,a[href],[tabindex],[contenteditable="true"]'
const dialogRoots = (root: HTMLElement) => [root, ...Array.from(document.querySelectorAll<HTMLElement>('[data-dialog-owner]'))
  .filter((node) => node.dataset.dialogOwner === root.dataset.dialogId)]
const focusables = (root: HTMLElement) => Array.from(new Set(dialogRoots(root).flatMap((node) =>
  Array.from(node.querySelectorAll<HTMLElement>(focusableSelector)))))
  .filter((node) => node.tabIndex >= 0 && !node.matches(':disabled') && !node.closest('[inert]') && node.getClientRects().length > 0)
const focusFirst = (root: HTMLElement) => (focusables(root)[0] ?? root).focus({ preventScroll: true })

const Dialog = ({
  open: requestedOpen,
  motionOrigin,
  title,
  description,
  children,
  actions,
  footer,
  onClose,
  onExited,
  closeOnOverlay = true,
  closeOnEsc = true,
  size = 'md'
}: DialogProps) => {
  const parentClosing = useContext(DialogClosingContext)
  const open = requestedOpen && !parentClosing
  const [present, setPresent] = useState(open)
  const overlayRef = useRef<HTMLDivElement>(null)
  const titleId = useId()
  const descriptionId = useId()
  const hasDescription = Boolean(description || children)

  const dialogRef = useRef<HTMLDivElement>(null)
  const configRef = useRef({ onClose, closeOnEsc, onExited })
  configRef.current = { onClose, closeOnEsc, onExited }
  const wasOpen = useRef(false)
  const restoreAfterCommit = useRef(false)
  const returnFocusRef = useRef<Element | null>(null)
  if (open && !wasOpen.current) returnFocusRef.current = document.activeElement
  wasOpen.current = open

  useLayoutEffect(() => {
    if (!open || !dialogRef.current) return
    restoreAfterCommit.current = false
    if (overlayRef.current) overlayRef.current.inert = false
    const root = dialogRef.current
    // Descendant dialogs mount before their parents; keep them above the parent.
    const childIndex = dialogStack.findIndex((node) => root.contains(node))
    if (childIndex < 0) dialogStack.push(root)
    else dialogStack.splice(childIndex, 0, root)
    const isTop = () => dialogStack[dialogStack.length - 1] === root
    if (isTop()) focusFirst(root)

    const handleKeyDown = (event: KeyboardEvent) => {
      if (!isTop() || event.defaultPrevented) return
      if (event.key === 'Escape') {
        event.preventDefault()
        event.stopImmediatePropagation()
        if (configRef.current.closeOnEsc) configRef.current.onClose?.()
      } else if (event.key === 'Tab') {
        const nodes = focusables(root)
        const index = nodes.indexOf(document.activeElement as HTMLElement)
        if (!nodes.length || index < 0 || event.shiftKey && index === 0 || !event.shiftKey && index === nodes.length - 1) {
          event.preventDefault()
          const next = event.shiftKey ? nodes[nodes.length - 1] : nodes[0]
          const target = next ?? root
          target.focus({ preventScroll: true })
        }
      }
    }
    const handleFocusIn = (event: FocusEvent) => {
      if (!isTop() || !(event.target instanceof Node)) return
      if (!dialogRoots(root).some((node) => node.contains(event.target as Node))) focusFirst(root)
    }
    document.addEventListener('keydown', handleKeyDown)
    document.addEventListener('focusin', handleFocusIn)
    return () => {
      const restore = isTop()
      const index = dialogStack.indexOf(root)
      if (index >= 0) dialogStack.splice(index, 1)
      document.removeEventListener('keydown', handleKeyDown)
      document.removeEventListener('focusin', handleFocusIn)
      restoreAfterCommit.current = restore
      if (restore) {
        const previous = returnFocusRef.current
        if (previous instanceof HTMLElement && previous.isConnected) previous.focus({ preventScroll: true })
        else if (dialogStack.length) focusFirst(dialogStack[dialogStack.length - 1])
      }
    }
  }, [open])

  useLayoutEffect(() => {
    const overlay = overlayRef.current
    const panel = dialogRef.current
    if (!overlay || !panel) return
    overlay.inert = !open
    if (open) {
      setPresent(true)
      // A caller may clear its draft and footer in the same render that closes it.
      const rememberHeight = () => panel.style.setProperty('--dialog-exit-height', panel.offsetHeight + 'px')
      rememberHeight()
      const observer = new ResizeObserver(rememberHeight)
      observer.observe(panel)
      return () => observer.disconnect()
    }

    // React may restore the previously focused close button during DOM commit.
    // Once the exiting layer is inert, return focus to its opener again if needed.
    const previous = returnFocusRef.current
    if (restoreAfterCommit.current && previous instanceof HTMLElement && previous.isConnected
        && (document.activeElement === document.body || panel.contains(document.activeElement))) {
      previous.focus({ preventScroll: true })
    }
    restoreAfterCommit.current = false

    // Portalled dropdowns sit outside the overlay's inert subtree.
    const portals = dialogRoots(panel).slice(1)
    for (const portal of portals) portal.setAttribute('data-dialog-exiting', '')
    let active = true
    const transitions = overlay.getAnimations()
    const finishExit = () => {
      if (!active) return
      setPresent(false)
      configRef.current.onExited?.()
    }
    if (!transitions.length) finishExit()
    else void Promise.allSettled(transitions.map((animation) => animation.finished)).then(finishExit)
    return () => {
      active = false
      for (const portal of portals) portal.removeAttribute('data-dialog-exiting')
    }
  }, [open, present])

  if ((!open && !present) || parentClosing) return null

  return (
    <DialogClosingContext.Provider value={!open}>
    <DialogScopeContext.Provider value={titleId}>
    <div
      ref={overlayRef}
      className="k-dialog__overlay"
      data-closing={!open || undefined}
      aria-hidden={!open || undefined}
      onClick={() => {
        if (open && closeOnOverlay) onClose?.()
      }}
    >
      <div
        ref={dialogRef}
        tabIndex={-1}
        data-dialog-id={titleId}
        className={`k-dialog k-dialog--${size}${motionOrigin ? ' k-dialog--anchored' : ''}`}
        style={motionOrigin ? {
          '--origin-x': `${motionOrigin.left + motionOrigin.width / 2}px`,
          '--origin-y': `${motionOrigin.top + motionOrigin.height / 2}px`,
          '--origin-width': `${motionOrigin.width}px`,
          '--origin-height': `${motionOrigin.height}px`
        } as CSSProperties : undefined}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={hasDescription ? descriptionId : undefined}
        onClick={(event) => event.stopPropagation()}
      >
        <header className="k-dialog__header">
          <h2 id={titleId} className="k-dialog__title">
            {title}
          </h2>
          <button
            type="button"
            className="k-dialog__close"
            aria-label="Close dialog"
            onClick={() => onClose?.()}
          >
            <span aria-hidden="true">×</span>
          </button>
        </header>
        <div id={descriptionId} className="k-dialog__body">
          {description ? <p className="k-dialog__description">{description}</p> : null}
          {children}
        </div>
        {footer ??
          (actions && actions.length > 0 ? (
            <footer className="k-dialog__footer">
              {actions.map((action) => (
                <Button
                  key={action.key}
                  variant={action.variant}
                  status={action.status}
                  onClick={action.onClick}
                >
                  {action.label}
                </Button>
              ))}
            </footer>
          ) : null)}
      </div>
    </div>
    </DialogScopeContext.Provider>
    </DialogClosingContext.Provider>
  )
}

export default Dialog
