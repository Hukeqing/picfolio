import type { ChangeEvent, Dispatch, RefObject, SetStateAction } from 'react'
import Button from '../../../component/button'
import Radio from '../../../component/radio'
import type { SelectFieldOption } from '../../../component/select-field'
import Slider from '../../../component/slider'
import type { ItemFilters } from '../types'
import type { PicturesDisplayMode } from '../hooks/usePicturesSection'
import ActivePictureFilters from './ActivePictureFilters'

type Props = {
  filters: ItemFilters
  setFilters: Dispatch<SetStateAction<ItemFilters>>
  tagNameMap: Map<string, string>
  orderOptions: SelectFieldOption[]
  itemListWidth: number
  itemListWidthMin: number
  itemListWidthMax: number
  displayMode: PicturesDisplayMode
  setItemListWidth: (value: number) => void
  setDisplayMode: (mode: PicturesDisplayMode) => void
  canUploadImage: boolean
  isUploadingImage: boolean
  uploadInputRef: RefObject<HTMLInputElement>
  handleUploadImage: (event: ChangeEvent<HTMLInputElement>) => void
  triggerUploadPicker: () => void
  isLoadingItems: boolean
  loadItems: (page: number, append: boolean) => Promise<void>
  openFilterDialog: () => void
  onToggleNavDrawer: () => void
}

const PicturesToolbar = ({
  filters, setFilters, tagNameMap, orderOptions, itemListWidth, itemListWidthMin, itemListWidthMax, displayMode,
  setItemListWidth, setDisplayMode, canUploadImage, isUploadingImage, uploadInputRef, handleUploadImage,
  triggerUploadPicker, isLoadingItems, loadItems, openFilterDialog, onToggleNavDrawer
}: Props) => {
  const activeFilterCount = Number(filters.tagIds.length > 0) + Number(Boolean(filters.startTime || filters.endTime))

  return (
    <>
    <div className="home__top-left">
      <button type="button" className="home__menu-toggle" onClick={onToggleNavDrawer} aria-label="打开页面导航">
        <span className="home__menu-toggle-icon" aria-hidden="true">☰</span>
      </button>
      <div className="home__radio-controls">
        <div className="home__order">
          <Radio
            options={orderOptions}
            value={filters.order}
            onChange={(order) => setFilters((prev) => ({ ...prev, order }))}
            ariaLabel="排序方式"
          />
        </div>
        <div className="home__display-mode">
          <Radio
            options={[
              { key: 'masonry', label: '瀑布流' },
              { key: 'rows', label: '水平排布' }
            ]}
            value={displayMode}
            onChange={(nextMode) => setDisplayMode(nextMode as PicturesDisplayMode)}
            ariaLabel="展示方式"
          />
        </div>
      </div>
      <div className="home__width-slider">
        <Slider value={itemListWidth} min={itemListWidthMin} max={itemListWidthMax} step={10}
          leftText={displayMode === 'masonry' ? '图片宽度' : '行高'} rightText="px"
          formatValue={(value) => String(value)} onChange={setItemListWidth} />
      </div>
    </div>
    <div className="home__top-actions">
      {canUploadImage ? <>
        <Button variant="primary" status={isUploadingImage ? 'loading' : 'normal'} onClick={triggerUploadPicker}>上传图片</Button>
        <input ref={uploadInputRef} type="file" accept="image/*" style={{ display: 'none' }} onChange={(event) => handleUploadImage(event)} />
      </> : null}
      <Button variant="neutral" onClick={openFilterDialog}>
        {activeFilterCount > 0 ? `筛选 · ${activeFilterCount}` : '筛选'}
      </Button>
      <ActivePictureFilters filters={filters} setFilters={setFilters} tagNameMap={tagNameMap} />
      <Button variant="neutral" status={isLoadingItems ? 'loading' : 'normal'} onClick={() => void loadItems(1, false)}>Refresh</Button>
    </div>
    </>
  )
}

export default PicturesToolbar
