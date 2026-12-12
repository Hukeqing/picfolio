import TagAliasEditor from './TagAliasEditor'
import Dialog from '../../../component/dialog'
import InputField from '../../../component/input-field'
import SelectField from '../../../component/select-field'
import type { SelectFieldOption, SelectFieldValue } from '../../../component/select-field'
import type { TagTreeNode } from '../types'

export type EditTagMode = 'all' | 'name' | 'parent' | 'aliases'

type Props = {
  open: boolean
  mode: EditTagMode
  tag: TagTreeNode | null
  aliases: string[]
  onAliasesChange: (aliases: string[]) => void
  saving: boolean
  name: string
  onNameChange: (value: string) => void
  parentId: number | null
  onParentChange: (value: number | null) => void
  parentOptions: SelectFieldOption[]
  excludedParentIds: number[]
  onClose: () => void
  onSave: () => void
}

export default function EditTagDialog({
  open, mode, tag, aliases, onAliasesChange, saving, name, onNameChange, parentId, onParentChange,
  parentOptions, excludedParentIds, onClose, onSave
}: Props) {
  const title = mode === 'aliases' ? '管理别名' : mode === 'name' ? '重命名标签' : mode === 'parent' ? '更改上级标签' : '编辑标签'

  return (
    <Dialog
      open={open}
      title={title}
      description={tag ? `标签：${tag.name}` : undefined}
      onClose={onClose}
      closeOnOverlay={!saving}
      closeOnEsc={!saving}
      actions={[
        { key: 'cancel', label: '取消', variant: 'neutral', status: saving ? 'disabled' : 'normal', onClick: onClose },
        { key: 'confirm', label: '保存', variant: 'primary', status: saving ? 'loading' : 'normal', onClick: onSave }
      ]}
    >
      <div className="home__tag-form">
        {mode === 'all' || mode === 'name' ? (
          <InputField
            value={name}
            onChange={(event) => onNameChange(event.target.value)}
            placeholder="输入标签名称"
            leftText="名称"
            status={saving ? 'disabled' : 'normal'}
          />
        ) : null}
        {mode === 'all' || mode === 'parent' ? (
          <SelectField
            options={parentOptions}
            value={parentId === null ? 'root' : String(parentId)}
            mode="single"
            leftText="上级标签"
            disabled={saving}
            forcedUnselectedKeys={excludedParentIds.map(String)}
            onChange={(next: SelectFieldValue) => {
              const value = Array.isArray(next) ? (next[0] ?? 'root') : (next || 'root')
              onParentChange(value === 'root' ? null : Number(value))
            }}
            placeholder="选择上级标签"
            searchPlaceholder="搜索上级标签"
          />
        ) : null}
        {mode === 'all' || mode === 'aliases' ? <TagAliasEditor name={name} onNameChange={onNameChange} value={aliases} onChange={onAliasesChange} disabled={saving} /> : null}
      </div>
    </Dialog>
  )
}
