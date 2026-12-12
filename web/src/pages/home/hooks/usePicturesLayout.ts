import { useMemo } from 'react'
import type { ItemSummary } from '../types'
import {
  buildMasonryColumnItems,
  buildPictureRowLayouts,
  getPictureRowLayoutsHeight,
  type PictureRowLayout
} from '../utils'

export type RowLayout = PictureRowLayout

type UsePicturesLayoutParams = {
  imageItems: ItemSummary[]
  masonryColumns: number
  masonryColumnWidth: number
  itemListWidth: number
  listContainerWidth: number
}

export const usePicturesLayout = ({
  imageItems,
  masonryColumns,
  masonryColumnWidth,
  itemListWidth,
  listContainerWidth
}: UsePicturesLayoutParams) => {
  const masonryColumnItems = useMemo(() => {
    const columnWidth = masonryColumnWidth > 0 ? masonryColumnWidth : itemListWidth
    return buildMasonryColumnItems(imageItems, masonryColumns, columnWidth)
  }, [imageItems, masonryColumns, masonryColumnWidth, itemListWidth])

  const renderColumnWidth = masonryColumnWidth > 0 ? masonryColumnWidth : itemListWidth
  const rowLayouts = useMemo<RowLayout[]>(
    () => buildPictureRowLayouts(imageItems, itemListWidth, listContainerWidth),
    [imageItems, itemListWidth, listContainerWidth]
  )

  const rowLayoutsHeight = useMemo(
    () => getPictureRowLayoutsHeight(rowLayouts),
    [rowLayouts]
  )

  return { masonryColumnItems, renderColumnWidth, rowLayouts, rowLayoutsHeight }
}
