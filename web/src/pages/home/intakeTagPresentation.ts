import type { SelectFieldOption } from '../../component/select-field'
import type { TagMatch } from './tagAliasSuggestions'

/** Role belongs to this intake, not to the global tag definition. */
export function markArtistTagOptions(options: SelectFieldOption[], artistName: string, matches: TagMatch[]): SelectFieldOption[] {
  const match = artistName.trim() ? matches.find((entry) => entry.term === artistName.trim()) : undefined
  const exactIds = new Set<string>()
  const collect = (items: SelectFieldOption[]) => {
    for (const item of items) {
      if (artistName.trim() && [item.label, ...(item.searchKeywords ?? [])].some((term) => term.trim() === artistName.trim())) exactIds.add(item.key)
      collect(item.children ?? [])
    }
  }
  collect(options)
  if (match?.status === 'matched') for (const tag of match.candidates) exactIds.add(String(tag.id))
  const walk = (items: SelectFieldOption[]): SelectFieldOption[] => items.map((item) => ({
    ...item, badge: exactIds.has(item.key) ? '画师' : undefined,
    children: item.children ? walk(item.children) : undefined
  }))
  return walk(options)
}
