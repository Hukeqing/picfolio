import { useTagBatchParent } from '../hooks/useTagBatchParent'
import TagAliasEditor from './TagAliasEditor'
import Button from '../../../component/button'
import Dialog from '../../../component/dialog'
import InputField from '../../../component/input-field'
import SelectField from '../../../component/select-field'
import type { SelectFieldOption, SelectFieldValue } from '../../../component/select-field'
import TagColumnBrowser from './tags/TagColumnBrowser'
import type { TagTreeNode } from '../types'

type TagsSectionProps = {
  canManageTags: boolean
  onNavigate: (path: string) => void
  isLoadingTags: boolean
  tagTree: TagTreeNode[]
  levelPath: TagTreeNode[]
  missingLevel: boolean
  onBrowseTag: (id: number | null) => void
  searchKeyword: string
  setSearchKeyword: (value: string) => void
  openAddTagDialog: (parentId?: number | null, lockParent?: boolean) => void
  fetchTags: () => Promise<void>
  applyTagFilter: (node: TagTreeNode) => void
  openEditTagDialog: (tag: TagTreeNode) => void
  openDeleteTagDialog: (tag: TagTreeNode) => void
  isTagDialogOpen: boolean
  closeAddTagDialog: () => void
  isAddingTag: boolean
  handleAddTag: () => Promise<void>
  tagFormAliases: string[]
  setTagFormAliases: (aliases: string[]) => void
  tagFormName: string
  setTagFormName: (value: string) => void
  parentSelectOptions: SelectFieldOption[]
  tagFormParentId: number | null
  isTagParentLocked: boolean
  setTagFormParentId: (value: number | null) => void
  isDeleteDialogOpen: boolean
  tagToDelete: TagTreeNode | null
  deletingTagIds: Record<number, boolean>
  closeDeleteTagDialog: () => void
  handleDeleteTag: (id: number) => Promise<boolean>
  setIsDeleteDialogOpen: (value: boolean) => void
  setTagToDelete: (value: TagTreeNode | null) => void
}

export default function TagsSection(props: TagsSectionProps) {
  const {
    isLoadingTags,
    tagTree,
    levelPath,
    missingLevel,
    onBrowseTag,
    searchKeyword,
    setSearchKeyword,
    openAddTagDialog,
    fetchTags,
    applyTagFilter,
    openEditTagDialog,
    openDeleteTagDialog,
    isTagDialogOpen,
    closeAddTagDialog,
    isAddingTag,
    handleAddTag,
    tagFormAliases,
    setTagFormAliases,
    tagFormName,
    setTagFormName,
    parentSelectOptions,
    tagFormParentId,
    isTagParentLocked,
    setTagFormParentId,
    isDeleteDialogOpen,
    tagToDelete,
    deletingTagIds,
    closeDeleteTagDialog,
    handleDeleteTag,
    setIsDeleteDialogOpen,
    setTagToDelete
  } = props

  const batch = useTagBatchParent(tagTree, fetchTags, props.onNavigate)

  return (
    <section className="home__panel home__panel--tags">
      <TagColumnBrowser
        batch={batch}
        canManageTags={props.canManageTags}
        isLoadingTags={isLoadingTags}
        tagTree={tagTree}
        levelPath={levelPath}
        missingLevel={missingLevel}
        onBrowseTag={onBrowseTag}
        openAddTagDialog={openAddTagDialog}
        fetchTags={fetchTags}
        searchKeyword={searchKeyword}
        onSearchKeywordChange={setSearchKeyword}
        onApplyTagFilter={applyTagFilter}
        onOpenEditTagDialog={openEditTagDialog}
        onOpenDeleteTagDialog={openDeleteTagDialog}
      />
      <Dialog open={batch.targets !== null && batch.operation === 'parent'} title="批量更改上级标签"
        onClose={batch.close} closeOnEsc={!batch.saving} closeOnOverlay={!batch.saving}
        actions={[
          { key: 'cancel', label: '取消', variant: 'neutral', status: batch.saving ? 'disabled' : 'normal', onClick: batch.close },
          { key: 'save', label: `保存 ${batch.targets?.length ?? 0} 个标签`, variant: 'primary', status: batch.saving ? 'loading' : 'normal', onClick: () => void batch.save() }
        ]}>
        <p className="home__tag-batch-summary">将以下 {batch.targets?.length ?? 0} 个标签直接移到同一个上级下，未选中的子标签随原标签移动。</p>
        <div className="home__tag-batch-targets">{batch.targets?.map((tag) => <span key={tag.id}>{tag.name}</span>)}</div>
        <SelectField leftText="上级标签" options={batch.options} mode="single" disabled={batch.saving}
          value={batch.parentId === null ? 'root' : String(batch.parentId)} searchPlaceholder="搜索上级标签"
          onChange={(next) => { const key = Array.isArray(next) ? next[0] : next; batch.setParentId(!key || key === 'root' ? null : Number(key)) }} />
        {batch.error ? <p className="home__tag-batch-error" role="alert">{batch.error}</p> : null}
      </Dialog>
      <Dialog open={batch.targets !== null && batch.operation === 'merge'} title="合并标签"
        onClose={batch.close} closeOnEsc={!batch.saving} closeOnOverlay={!batch.saving}
        actions={[
          { key: 'cancel', label: '取消', variant: 'neutral', status: batch.saving ? 'disabled' : 'normal', onClick: batch.close },
          { key: 'merge', label: `合并并移除 ${(batch.targets?.length ?? 1) - 1} 个标签`, variant: 'danger', status: batch.saving ? 'loading' : batch.keepId === null ? 'disabled' : 'normal', onClick: () => void batch.save() }
        ]}>
        <p className="home__tag-batch-summary">仅保留下方选定的标签，其他标签将被删除。其他标签的主名称、所有别名、图片绑定和子标签归入保留标签，重复项自动合并。</p>
        <div className="home__tag-batch-targets">{batch.targets?.map((tag) => <span key={tag.id}>{tag.name}</span>)}</div>
        <SelectField leftText="保留标签" options={(batch.targets ?? []).map((tag) => ({ key: String(tag.id), label: tag.name }))}
          mode="single" disabled={batch.saving} value={batch.keepId === null ? '' : String(batch.keepId)} searchPlaceholder="搜索所选标签"
          onChange={(next) => { const key = Array.isArray(next) ? next[0] : next; batch.setKeepId(key ? Number(key) : null) }} />
        <p className="home__tag-batch-summary">保留标签的主名称不变，其他主名称转为别名；涉及上下级时会调整层级以避免循环。此操作无法一键撤销。</p>
        {batch.error ? <p className="home__tag-batch-error" role="alert">{batch.error}</p> : null}
      </Dialog>
      <Dialog
        open={isTagDialogOpen}
        title="新增标签"
        description="为图片分组创建一个新标签。"
        onClose={closeAddTagDialog}
        closeOnOverlay={!isAddingTag}
        closeOnEsc={!isAddingTag}
        actions={[
          {
            key: 'cancel',
            label: '取消',
            variant: 'neutral',
            status: isAddingTag ? 'disabled' : 'normal',
            onClick: closeAddTagDialog
          },
          {
            key: 'confirm',
            label: '新增',
            variant: 'primary',
            status: isAddingTag ? 'loading' : 'normal',
            onClick: () => void handleAddTag()
          }
        ]}
      >
        <div className="home__tag-form">
          <InputField
            status={isAddingTag ? 'disabled' : 'normal'}
            value={tagFormName}
            onChange={(event) => setTagFormName(event.target.value)}
            placeholder="输入标签名称"
            leftText="名称"
          />
          <SelectField
            options={parentSelectOptions}
            value={tagFormParentId === null ? 'root' : String(tagFormParentId)}
            mode="single"
            leftText="父标签"
            disabled={isTagParentLocked || isAddingTag}
            onChange={(next: SelectFieldValue) => {
              const value = Array.isArray(next) ? (next[0] ?? 'root') : (next || 'root')
              setTagFormParentId(value === 'root' ? null : Number(value))
            }}
            placeholder="选择父级标签"
            searchPlaceholder="搜索父级标签"
          />
          <TagAliasEditor name={tagFormName} onNameChange={setTagFormName} value={tagFormAliases} onChange={setTagFormAliases} disabled={isAddingTag} />
        </div>
      </Dialog>
      <Dialog
        open={isDeleteDialogOpen}
        title="删除标签"
        description={tagToDelete ? `确定要删除「${tagToDelete.name}」吗？` : '确定要删除该标签吗？'}
        onClose={closeDeleteTagDialog}
        closeOnOverlay={tagToDelete ? !deletingTagIds[tagToDelete.id] : true}
        closeOnEsc={tagToDelete ? !deletingTagIds[tagToDelete.id] : true}
        actions={[
          {
            key: 'cancel',
            label: '取消',
            variant: 'neutral',
            status: tagToDelete && deletingTagIds[tagToDelete.id] ? 'disabled' : 'normal',
            onClick: closeDeleteTagDialog
          },
          {
            key: 'confirm',
            label: '删除',
            variant: 'danger',
            status: tagToDelete && deletingTagIds[tagToDelete.id] ? 'loading' : 'normal',
            onClick: () => {
              if (!tagToDelete) return
              void (async () => {
                const success = await handleDeleteTag(tagToDelete.id)
                if (success) {
                  setIsDeleteDialogOpen(false)
                  setTagToDelete(null)
                }
              })()
            }
          }
        ]}
      />
    </section>
  )
}
