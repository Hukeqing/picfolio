type InternalLinkClick = {
  defaultPrevented: boolean
  button: number
  metaKey: boolean
  ctrlKey: boolean
  shiftKey: boolean
  altKey: boolean
  preventDefault: () => void
}

/** Intercept ordinary clicks while preserving native new-tab/window actions. */
export const navigateInternalLink = (
  event: InternalLinkClick,
  path: string,
  onNavigate: (path: string) => void
) => {
  if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return
  event.preventDefault()
  onNavigate(path)
}
