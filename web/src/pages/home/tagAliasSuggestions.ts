/** Keep source spelling intact apart from the shared surrounding-whitespace rule. */
export const intakeMatchTerms = (tags: string[] = [], artistName?: string | null): string[] =>
  Array.from(new Set([...tags, artistName ?? ''].map((term) => term.trim()).filter(Boolean)))

export type TagMatch = {
  term: string
  status: 'matched' | 'unmatched'
  candidates: Array<{ id: number; name: string; matched_by: 'name' | 'alias' }>
}
export const matchedTagIds = (matches: TagMatch[]): number[] => Array.from(new Set(
  matches.filter((match) => match.status === 'matched').flatMap((match) => match.candidates.map((candidate) => candidate.id))
))
export const mergeSuggestedTags = (selected: number[], suggestions: number[]): number[] => Array.from(new Set([...selected, ...suggestions]))

/** Guards a review draft against late responses and automatic reselection. */
export class TagSuggestionSession {
  private generation = 0
  private request = 0
  edited = false
  key = ''
  open(key: string) { this.key = key; this.generation += 1; this.request += 1; this.edited = false }
  edit() { this.edited = true }
  context() { return this.generation }
  isCurrentContext(context: number) { return context === this.generation && this.key !== '' }
  begin() { this.request += 1; return { context: this.generation, request: this.request } }
  accepts(token: { context: number; request: number }) {
    return this.isCurrentContext(token.context) && token.request === this.request
  }
}

export const splitPastedAliases = (alias: string, start: number, end: number, pasted: string): string[] =>
  (alias.slice(0, start) + pasted + alias.slice(end)).split(/\r?\n/).map((part) => part.trim()).filter(Boolean)

export const sourceTagCreatePayload = (term: string, name: string, parentId: number | null) => ({
  name: name.trim(),
  parent_id: parentId,
  aliases: term.trim() === name.trim() ? [] : [term.trim()]
})

export const swapTagNameWithAlias = (name: string, aliases: string[], index: number) => {
  const nextName = aliases[index]?.trim()
  if (!nextName || Array.from(name.trim()).length > 200) return { name, aliases }
  const nextAliases = aliases.map((alias, i) => (i === index ? name : alias).trim())
    .filter((alias) => alias !== '' && alias !== nextName)
  return { name: nextName, aliases: Array.from(new Set(nextAliases)) }
}

/** A newly created tag is identified by its unique formal name, even if aliases also match. */
export const createdTagId = (matches: TagMatch[] | null | undefined, name: string): number | null => {
  const candidate = matches?.flatMap((match) => match.candidates).find((tag) => tag.name === name.trim())
  return candidate?.id ?? null
}
