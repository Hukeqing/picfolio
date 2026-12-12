import { useCallback, useState, type Dispatch, type SetStateAction } from 'react'
import type { ItemFilters } from '../types'
import {
  createPictureFilterDraft,
  validatePictureFilterDraft,
  type PictureFilterDraft
} from '../utils'

type Params = {
  filters: ItemFilters
  setFilters: Dispatch<SetStateAction<ItemFilters>>
}

const resolveDraftValue = <T,>(value: SetStateAction<T>, previous: T): T =>
  typeof value === 'function' ? (value as (current: T) => T)(previous) : value

export const usePicturesFilters = ({ filters, setFilters }: Params) => {
  const [isFilterDialogOpen, setIsFilterDialogOpen] = useState(false)
  const [filterDraft, setFilterDraft] = useState<PictureFilterDraft>(() => createPictureFilterDraft(filters))
  const [filterError, setFilterError] = useState('')

  const setFilterTagIds = useCallback((value: SetStateAction<string[]>) => {
    setFilterDraft((previous) => ({
      ...previous,
      tagIds: resolveDraftValue(value, previous.tagIds)
    }))
    setFilterError('')
  }, [])

  const setFilterStartTime = useCallback((value: SetStateAction<string>) => {
    setFilterDraft((previous) => ({
      ...previous,
      startTime: resolveDraftValue(value, previous.startTime)
    }))
    setFilterError('')
  }, [])

  const setFilterEndTime = useCallback((value: SetStateAction<string>) => {
    setFilterDraft((previous) => ({
      ...previous,
      endTime: resolveDraftValue(value, previous.endTime)
    }))
    setFilterError('')
  }, [])

  const openFilterDialog = () => {
    setFilterDraft(createPictureFilterDraft(filters))
    setFilterError('')
    setIsFilterDialogOpen(true)
  }

  const closeFilterDialog = () => {
    setIsFilterDialogOpen(false)
    setFilterError('')
  }

  const resetFilterDraft = () => {
    setFilterDraft({ tagIds: [], startTime: '', endTime: '' })
    setFilterError('')
  }

  const applyFilter = () => {
    setFilterError('')
    const validation = validatePictureFilterDraft(filterDraft)
    if (validation.error) {
      setFilterError(validation.error)
      return
    }
    setFilters((prev) => {
      return { ...prev, ...validation.draft }
    })
    setIsFilterDialogOpen(false)
  }

  return {
    isFilterDialogOpen,
    filterTagIds: filterDraft.tagIds,
    setFilterTagIds,
    filterStartTime: filterDraft.startTime,
    setFilterStartTime,
    filterEndTime: filterDraft.endTime,
    setFilterEndTime,
    filterError,
    openFilterDialog,
    closeFilterDialog,
    resetFilterDraft,
    applyFilter
  }
}
