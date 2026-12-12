import type { Dispatch, SetStateAction } from 'react'
import Tag from '../../../component/tag'
import type { ItemFilters } from '../types'

type Props = {
  filters: ItemFilters
  setFilters: Dispatch<SetStateAction<ItemFilters>>
  tagNameMap: Map<string, string>
}

const formatDateRange = (startTime: string, endTime: string): string => {
  if (startTime && endTime) return `日期：${startTime} 至 ${endTime}`
  if (startTime) return `日期：${startTime} 起`
  return `日期：截至 ${endTime}`
}

const formatTagSummary = (tagIds: string[], tagNameMap: Map<string, string>): string => {
  const firstTagName = tagNameMap.get(tagIds[0]) ?? tagIds[0]
  if (tagIds.length === 1) return `标签：${firstTagName}`
  return `标签：${firstTagName} +${tagIds.length - 1}`
}

const ActivePictureFilters = ({ filters, setFilters, tagNameMap }: Props) => {
  const hasDateRange = Boolean(filters.startTime || filters.endTime)

  if (filters.tagIds.length === 0 && !hasDateRange) return null

  return (
    <div className="home__active-filters" aria-label="当前筛选条件">
      {filters.tagIds.length > 0 ? (
        <Tag
          variant="neutral"
          className="home__filter-summary"
          removable
          onRemove={() => setFilters((prev) => ({ ...prev, tagIds: [] }))}
        >
          {formatTagSummary(filters.tagIds, tagNameMap)}
        </Tag>
      ) : null}
      {hasDateRange ? (
        <Tag
          variant="neutral"
          className="home__filter-summary"
          removable
          onRemove={() => setFilters((prev) => ({ ...prev, startTime: '', endTime: '' }))}
        >
          {formatDateRange(filters.startTime, filters.endTime)}
        </Tag>
      ) : null}
    </div>
  )
}

export default ActivePictureFilters
