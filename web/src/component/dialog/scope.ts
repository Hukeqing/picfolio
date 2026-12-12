import { createContext } from 'react'

// Floating controls rendered through portals remain part of their owning dialog.
export const DialogScopeContext = createContext<string | null>(null)
