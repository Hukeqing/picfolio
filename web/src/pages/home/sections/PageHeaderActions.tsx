import { createContext, useContext } from 'react'
import type { ReactNode } from 'react'
import { createPortal } from 'react-dom'

// Each section owns its controls; Home provides their single visible toolbar slot.
export const PageHeaderActionsContext = createContext<HTMLDivElement | null>(null)

export default function PageHeaderActions({ children }: { children: ReactNode }) {
  const host = useContext(PageHeaderActionsContext)
  return host ? createPortal(children, host) : null
}
