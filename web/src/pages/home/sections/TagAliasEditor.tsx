import { useEffect, useRef, useState } from 'react'
import { useContextMenu } from '../../../component/context-menu'
import { splitPastedAliases, swapTagNameWithAlias } from '../tagAliasSuggestions'
import InputField from '../../../component/input-field'
import Button from '../../../component/button'
import Tag from '../../../component/tag'

type Props = { name: string; onNameChange: (name: string) => void; value: string[]; onChange: (aliases: string[]) => void; disabled: boolean }

export default function TagAliasEditor({ name, onNameChange, value, onChange, disabled }: Props) {
  // Keep the unfinished input in the parent draft so clicking Save never loses it.
  // A different value from the parent resets the input (e.g. reopening a dialog).
  const { openMenu } = useContextMenu()
  const editorRef = useRef<HTMLDivElement>(null)
  const [pending, setPending] = useState<{ text: string; value: string[]; index?: number; originalValue?: string[] } | null>(null)
  const input = pending?.value === value ? pending.text : ''
  const editingIndex = pending?.value === value ? pending.index : undefined
  const aliases = input && editingIndex === undefined ? value.slice(0, -1) : value
  useEffect(() => {
    if (editingIndex === undefined) return
    const field = editorRef.current?.querySelector('input')
    field?.focus()
    field?.select()
  }, [editingIndex])
  const publish = (next: string[]) => {
    if (disabled) return
    setPending(null)
    onChange(Array.from(new Set(next.map((alias) => alias.trim()).filter(Boolean))))
  }
  const commit = () => { if (input.trim()) publish(value) }
  const cancelRename = () => {
    if (disabled) return
    if (pending?.originalValue) onChange(pending.originalValue)
    setPending(null)
  }

  return <div className="home__tag-alias-editor" ref={editorRef}>
    <div className="home__tag-alias-heading"><strong>别名</strong><span>主名称：{name.trim() || '尚未填写'}</span></div>
    {aliases.length ? <div className="home__tag-alias-chips" aria-label="已添加的别名">
      {aliases.map((alias, index) => <Tag key={`${index}-${alias}`} removable disabled={disabled}
        removeLabel={`移除别名「${alias}」`}
        onRemove={() => publish(value.filter((_, i) => i !== index))}
        onContextMenu={(event) => {
          event.preventDefault()
          event.stopPropagation()
          if (disabled) return
          openMenu(event, { items: [
            {
              key: 'rename-alias', label: '重命名别名', icon: <span aria-hidden="true">✎</span>, presentation: 'quick',
              onClick: () => setPending({ text: alias, value, index, originalValue: value })
            },
            {
              key: 'promote-alias', label: '设为主名称', icon: <span aria-hidden="true">⇄</span>,
              disabled: alias.trim() === name.trim() || Array.from(name.trim()).length > 200,
              onClick: () => {
                const swapped = swapTagNameWithAlias(name, value, index)
                onNameChange(swapped.name)
                publish(swapped.aliases)
              }
            },
            {
              key: 'remove-alias', label: '移除别名', icon: <span aria-hidden="true">×</span>, danger: true,
              onClick: () => publish(value.filter((_, i) => i !== index))
            }
          ] })
        }}>
        <span className="home__tag-alias-text">{alias}</span>
      </Tag>)}
    </div> : null}
    <div className="home__tag-alias-input">
      <InputField value={input} disabled={disabled} ariaLabel={editingIndex === undefined ? "添加别名" : "重命名别名"} placeholder="输入别名后按 Enter，可按行粘贴多个"
        leftText={editingIndex === undefined ? undefined : "重命名"}
        onChange={(event) => {
          if (disabled) return
          const text = event.target.value
          const next = editingIndex === undefined
            ? (text ? [...aliases, text] : aliases)
            : value.map((alias, index) => index === editingIndex ? text : alias)
          setPending(text || editingIndex !== undefined ? { text, value: next, index: editingIndex, originalValue: pending?.originalValue } : null)
          onChange(next)
        }}
        onKeyDown={(event) => {
          if (event.key === 'Escape' && editingIndex !== undefined) {
            event.preventDefault()
            event.stopPropagation()
            cancelRename()
            return
          }
          if (event.key !== 'Enter' || event.nativeEvent.isComposing) return
          event.preventDefault()
          event.stopPropagation()
          commit()
        }}
        onPaste={(event) => {
          const text = event.clipboardData.getData('text')
          if (!/[\r\n]/.test(text) || disabled) return
          event.preventDefault()
          const field = event.currentTarget
          const pasted = splitPastedAliases(input, field.selectionStart ?? 0, field.selectionEnd ?? input.length, text)
          const next = [...aliases]
          next.splice(editingIndex ?? next.length, editingIndex === undefined ? 0 : 1, ...pasted)
          publish(next)
        }} />
      <Button variant="neutral" status={disabled || !input.trim() ? 'disabled' : 'normal'} onClick={commit}>{editingIndex === undefined ? '添加' : '完成'}</Button>
      {editingIndex !== undefined ? <Button variant="neutral" status={disabled ? 'disabled' : 'normal'} onClick={cancelRename}>取消</Button> : null}
    </div>
    <small>最多 100 个，每个最多 200 字。大小写、全半角不同的词需分别设置。</small>
  </div>
}
