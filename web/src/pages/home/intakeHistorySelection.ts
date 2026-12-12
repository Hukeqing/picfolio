export type HistorySelection = { all: boolean; ids: number[]; excluded: number[] }
export const emptyHistorySelection = (): HistorySelection => ({ all: false, ids: [], excluded: [] })
export const historyRowSelected = (selection: HistorySelection, id: number) => selection.all ? !selection.excluded.includes(id) : selection.ids.includes(id)
export function toggleHistoryRows(selection: HistorySelection, ids: number[], checked: boolean): HistorySelection {
  const values = new Set(selection.all ? selection.excluded : selection.ids)
  for (const id of ids) {
    if (checked !== selection.all) values.add(id)
    else values.delete(id)
  }
  return selection.all ? { ...selection, excluded: [...values] } : { ...selection, ids: [...values] }
}
export function historySelectionPayload(selection: HistorySelection, filter: { q: string; status: string; artistId: string; artist?: string; provider?: string }) {
  return selection.all
    ? { mode: 'filter' as const, filter: { q: filter.q, status: filter.status || null, artist_id: filter.artistId, ...(filter.artist ? { artist: filter.artist } : {}), ...(filter.provider ? { provider: filter.provider } : {}) }, excluded_ids: selection.excluded }
    : { mode: 'ids' as const, ids: selection.ids }
}
export type HistoryBatchResult = {
  matched_count: number; success_count: number; skipped_count: number
  failures: Array<{ id: number; error: string }>
}
