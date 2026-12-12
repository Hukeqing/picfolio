import { useEffect, useState } from 'react'
import { emptyHistorySelection, historyRowSelected, historySelectionPayload, toggleHistoryRows } from '../intakeHistorySelection'
import type { HistorySelection } from '../intakeHistorySelection'

export function useIntakeHistorySelection(view: string, filters: { q: string; status: string; artistId: string; artist?: string; provider?: string }) {
  const key = JSON.stringify([view, filters])
  const [stored, setStored] = useState({ key, value: emptyHistorySelection() })
  useEffect(() => { setStored((previous) => previous.key === key ? previous : { key, value: emptyHistorySelection() }) }, [key])
  const value = stored.key === key ? stored.value : emptyHistorySelection()
  const update = (next: HistorySelection) => setStored({ key, value: next })
  return {
    value, selected: (id: number) => historyRowSelected(value, id),
    toggle: (ids: number[], checked: boolean) => update(toggleHistoryRows(value, ids, checked)),
    selectAll: () => update({ all: true, ids: [], excluded: [] }),
    clear: () => update(emptyHistorySelection()),
    retainFailures: (ids: number[]) => update({ all: false, ids, excluded: [] }),
    payload: () => historySelectionPayload(value, filters)
  }
}
