export type PageGap = { start: number; end: number }
export type PageEntry = number | PageGap

export function getPageEntries(page: number, totalPages: number, expanded: readonly number[] = []): PageEntry[] {
  if (totalPages < 1) return []

  const visible = new Set([1, totalPages])
  for (let number = Math.max(1, page - 2); number <= Math.min(totalPages, page + 2); number += 1) {
    visible.add(number)
  }
  for (const number of expanded) {
    if (number >= 1 && number <= totalPages) visible.add(number)
  }

  const entries: PageEntry[] = []
  let previous = 0
  for (const number of [...visible].sort((a, b) => a - b)) {
    if (number > previous + 1) entries.push({ start: previous + 1, end: number - 1 })
    entries.push(number)
    previous = number
  }
  return entries
}

export function getPagesFromGap({ start, end }: PageGap): number[] {
  const pages: number[] = []
  for (let page = start; page <= Math.min(start + 2, end); page += 1) pages.push(page)
  for (let page = Math.max(start + 3, end - 2); page <= end; page += 1) pages.push(page)
  return pages
}
