import { useEffect, useId, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import Dialog from '../../../component/dialog'
import Button from '../../../component/button'
import Tag from '../../../component/tag'
import SelectField from '../../../component/select-field'
import Radio from '../../../component/radio'
import InputField from '../../../component/input-field'
import type { TagTreeNode } from '../types'
import type { TagMatch } from '../tagAliasSuggestions'
import { findTagPath, toTagOptions } from '../utils'

type Props = {
  artistName?: string
  terms: string[]; matches: TagMatch[]; loading: boolean; error: string
  editable: boolean; disabled: boolean; savingTag: boolean; tagTree: TagTreeNode[]
  selectedTagIds: number[]
  onRematch: () => void; onAddSuggestions: () => void
  onAppendAlias: (term: string, ids: number[]) => Promise<boolean>
  onCreateTag: (term: string, name: string, parentId: number | null) => Promise<boolean>
  onEditorOpenChange: (open: boolean) => void
}
export default function IntakeSourceTags(props: Props) {
  const { artistName = '', terms, matches, loading, error, editable, disabled, savingTag, tagTree, selectedTagIds, onRematch, onAddSuggestions, onAppendAlias, onCreateTag, onEditorOpenChange } = props
  const [linking, setLinking] = useState<{ term: string; tagIds: string[]; mode: string; name: string; parentId: string } | null>(null)
  const [showAllTerms, setShowAllTerms] = useState(false)
  const groupsId = useId()
  const summaryRef = useRef<HTMLElement>(null)
  const triggerRef = useRef<HTMLButtonElement | null>(null)
  const editorRef = useRef<HTMLDivElement>(null)
  const editorOpen = editable && linking !== null
  useEffect(() => {
    if (editorOpen) editorRef.current?.querySelector<HTMLButtonElement>('button')?.focus()
    onEditorOpenChange(editorOpen)
    return () => onEditorOpenChange(false)
  }, [editorOpen, onEditorOpenChange])
  if (!terms.length) return null
  const blocked = disabled || savingTag
  const paths = linking?.tagIds.map((id) => findTagPath(tagTree, Number(id)).map((tag) => tag.name).join(' / ')).filter(Boolean) ?? []
  const artistTerm = artistName.trim()
  const sourceTerms = Array.from(new Set(terms)).filter((term) => term !== artistTerm)
  // Keep actionable terms first, and keep the artist visible outside the preview limit.
  const orderedTerms = editable && !loading && !error
    ? [...sourceTerms.filter((term) => matches.find((match) => match.term === term)?.status !== 'matched'),
       ...sourceTerms.filter((term) => matches.find((match) => match.term === term)?.status === 'matched')]
    : sourceTerms
  const previewLimit = 6
  const visibleTerms = new Set(showAllTerms ? orderedTerms : orderedTerms.slice(0, previewLimit))
  const hiddenCount = Math.max(0, orderedTerms.length - previewLimit)
  const hasSuggestions = matches.some((match) => match.status === 'matched' && match.candidates.some((tag) => !selectedTagIds.includes(tag.id)))
  const closeEditor = () => {
    if (blocked) return
    setLinking(null)
    if (triggerRef.current?.isConnected) triggerRef.current.focus()
    else summaryRef.current?.focus()
  }
  const saveEditor = async () => {
    if (!linking || blocked) return
    const saved = linking.mode === 'existing'
      ? await onAppendAlias(linking.term, linking.tagIds.map(Number))
      : await onCreateTag(linking.term, linking.name, linking.parentId === 'root' ? null : Number(linking.parentId))
    if (!saved) return
    setLinking(null)
    if (triggerRef.current?.isConnected) triggerRef.current.focus()
    else summaryRef.current?.focus()
  }
  return <><details open={editable} className="home__intake-source-tags">
    <summary ref={summaryRef} className="home__intake-source-summary">
      <span className="home__intake-source-heading">
        <svg className="home__intake-source-chevron" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m6 4 4 4-4 4" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" /></svg>
        标签建议 <span className="home__intake-source-count">{terms.length}</span>
      </span>
      <span className="home__intake-source-stats">{loading ? '正在匹配…' : error ? '匹配失败' : editable ? `${matches.filter((match) => match.status !== 'matched').length} 个未匹配` : '原始标签'}<span className="home__intake-source-expand-hint"> · 查看与设置</span></span>
    </summary>
    <div className="home__intake-source-content">
      {editable ? <div className="home__intake-source-toolbar">
        <Button variant="neutral" status={blocked || loading ? 'disabled' : 'normal'} onClick={onRematch}>重新检查</Button>
      </div> : null}
      {error ? <p role="alert" className="home__error">{error}</p> : null}
      {editable && hasSuggestions ? <div className="home__detail-actions"><Button variant="neutral" status={blocked || loading ? 'disabled' : 'normal'} onClick={onAddSuggestions}>选中已匹配标签</Button></div> : null}
      <div id={groupsId} className="home__intake-source-groups">
      {[
        ...(artistTerm ? [{ key: 'artist', title: '当前画师', terms: [artistTerm] }] : []),
        ...(editable && !loading && !error ? [false, true] : [null]).map((matchedGroup) => ({
          key: String(matchedGroup), title: matchedGroup === null ? '来源标签' : matchedGroup ? '已匹配标签' : '未匹配标签',
          terms: sourceTerms.filter((term) => matchedGroup === null || (matches.find((entry) => entry.term === term)?.status === 'matched') === matchedGroup)
        }))
      ].map((group) => {
        const groupTerms = group.key === 'artist' ? group.terms : group.terms.filter((term) => visibleTerms.has(term))
        if (!groupTerms.length) return null
        return <div className="home__intake-source-group" key={group.key}>
          <div className="home__intake-source-group-title">{group.title}{group.key !== 'artist' ? <span>{group.terms.length}</span> : null}</div>
          <div className="home__intake-source-chips">
            {groupTerms.map((term) => {
              const match = matches.find((entry) => entry.term === term)
              const matched = editable && match?.status === 'matched'
              const canChoose = editable && !loading && !error
              const selected = linking?.term === term
              const targets = matched ? match.candidates : []
              const content = <>
                {matched ? <svg className="home__intake-source-icon" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="m3.5 8 3 3 6-6" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" /></svg> : null}
                <span>{term}</span>
                {targets.length && (targets.length > 1 || targets[0].name !== term) ? <span className="home__intake-source-target">→ {targets.map((tag) => tag.name).join("、")}</span> : null}
              </>
              return canChoose ? <Button key={term} variant={selected || matched ? 'primary' : 'neutral'}
                className={`home__intake-source-chip${selected ? ' is-linking' : ''}`}
                aria-label={`${matched ? '管理匹配标签' : '处理未匹配标签'}：${term}`}
                title="使用已有标签或新建标签" status={blocked ? 'disabled' : 'normal'}
                onClick={(event) => { triggerRef.current = event.currentTarget; setLinking({ term, tagIds: [], mode: 'existing', name: term, parentId: 'root' }) }}>{content}</Button>
                : <span key={term}>
                    <Tag variant={matched ? 'primary' : 'neutral'} className="home__intake-source-chip">{content}</Tag>
                  </span>
            })}
          </div>
        </div>
      })}
      </div>
      {hiddenCount > 0 ? <div className="home__intake-source-more">
        <Button variant="neutral" aria-expanded={showAllTerms} aria-controls={groupsId}
          onClick={() => setShowAllTerms((previous) => !previous)}>
          {showAllTerms ? '收起更多标签' : `展开其余 ${hiddenCount} 个标签`}
        </Button>
      </div> : null}
    </div>
  </details>
      {editable ? createPortal(<Dialog open={Boolean(linking)} title={linking ? `为「${linking.term}」设置标签` : '设置标签'}
        onClose={closeEditor} closeOnEsc={!blocked} closeOnOverlay={!blocked}
        actions={linking ? [
          { key: 'cancel', label: '取消', variant: 'neutral', status: blocked ? 'disabled' : 'normal', onClick: closeEditor },
          { key: 'save', label: linking.mode === 'existing' ? '关联并选中' : '新建并使用', variant: 'primary',
            status: savingTag ? 'loading' : disabled || (linking.mode === 'existing' ? !linking.tagIds.length : !linking.name.trim()) ? 'disabled' : 'normal', onClick: () => void saveEditor() }
        ] : undefined}>
        {linking && <div ref={editorRef} className="home__intake-tag-editor">
        <Radio ariaLabel="标签处理方式" value={linking.mode} disabled={blocked}
          options={[{ key: 'existing', label: '使用已有标签' }, { key: 'new', label: '新建标签' }]}
          onChange={(mode) => setLinking({ ...linking, mode })} />
        {error ? <p role="alert" className="home__error">{error}</p> : null}
        {linking.mode === 'existing' ? <>
          <SelectField options={toTagOptions(tagTree)} value={linking.tagIds} mode="multiple" disabled={blocked}
            placeholder="选择要关联的标签（可多选）" searchPlaceholder="搜索名称或别名"
            onChange={(next) => setLinking({ ...linking, tagIds: Array.isArray(next) ? next : next ? [next] : [] })} />
          <small>{paths.length ? `已选择：${paths.join('；')}。` : ''}来源词将追加为所选标签的别名，今后同时匹配。已有的其他关联会保留。</small>
        </> : <>
          <InputField value={linking.name} leftText="名称" placeholder="输入新标签名称" disabled={blocked}
            onChange={(event) => setLinking({ ...linking, name: event.target.value })} />
          <SelectField options={[{ key: 'root', label: '无上级标签' }, ...toTagOptions(tagTree)]} value={linking.parentId}
            mode="single" leftText="上级标签" disabled={blocked} searchPlaceholder="搜索上级标签"
            onChange={(next) => setLinking({ ...linking, parentId: Array.isArray(next) ? next[0] ?? 'root' : next || 'root' })} />
          {linking.name.trim() !== linking.term.trim() ? <small>来源词「{linking.term}」会同时保存为新标签的别名，便于下次匹配。</small> : null}
        </>}
        <small>保存后会选中用于本次导入；取消导入也会保留创建的标签或别名。</small>
        </div>}
      </Dialog>, document.body) : null}
  </>
}
