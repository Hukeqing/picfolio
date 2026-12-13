import EmptyState from '../../../component/empty-state'
import PageHeaderActions from './PageHeaderActions'
import { IntakePendingCards } from './IntakeCards'
import { useManualIntake } from '../hooks/useManualIntake'
import { useIntakeHistorySelection } from '../hooks/useIntakeHistorySelection'
import type { HistoryBatchResult } from '../intakeHistorySelection'
import { markArtistTagOptions } from '../intakeTagPresentation'
import { useQuickCreateTag } from '../hooks/useQuickCreateTag'
import IntakeSourceTags from './IntakeSourceTags'
import { useIntakeTagSuggestions } from '../hooks/useIntakeTagSuggestions'
import { navigateInternalLink } from '../../../utils/navigation'
import { useCallback, useEffect, useRef, useState } from 'react'
import Button from '../../../component/button'
import Pagination from '../../../component/pagination'
import Checkbox from '../../../component/checkbox'
import Switch from '../../../component/switch'
import Dialog from '../../../component/dialog'
import InputField from '../../../component/input-field'
import SelectField from '../../../component/select-field'
import type { SelectFieldValue } from '../../../component/select-field'
import request from '../../../utils/request'
import toast from '../../../utils/toast'
import { findTagPath, toTagOptions } from '../utils'
import type { IntakePage, IntakeTask, TagTreeNode } from '../types'
import IntakeMediaPreview from './IntakeMediaPreview'
import { loadLatestIntake, intakeTitle } from '../intakeHistory'

type Props = { onNavigate: (path: string) => void; tagTree: TagTreeNode[]; onTagsChange: () => Promise<void>; view: View }
type View = 'pending' | 'history'

const anonymousProviders = [{ key: 'x', label: 'X' }, { key: 'bilibili', label: 'B 站' }]
const activeStatuses = new Set(['queued', 'resolving', 'downloading', 'retrying', 'approved', 'importing'])
const formatTime = (timestamp?: number | null) => timestamp ? new Date(timestamp * 1000).toLocaleString() : '—'
const statusLabel: Record<string, string> = {
  queued: '等待解析', resolving: '解析中', downloading: '下载中', retrying: '等待重试',
  staged: '待确认', approved: '等待导入', importing: '导入中', imported: '已导入',
  failed: '失败', rejected: '已拒绝', before_start: '早于起始时间'
}

export default function IntakesSection({ onNavigate, tagTree, onTagsChange, view }: Props) {
  const quickTag = useQuickCreateTag(onTagsChange, onNavigate)
  const [page, setPage] = useState(1)
  const [searchInput, setSearchInput] = useState('')
  const [artistInput, setArtistInput] = useState('')
  const [showTools, setShowTools] = useState(false)
  const [historyFilters, setHistoryFilters] = useState({ q: '', status: '', artistId: '', artist: '', provider: '' })
  const filterCount = [historyFilters.artist, historyFilters.status, historyFilters.provider].filter(Boolean).length
  const historySelection = useIntakeHistorySelection(view, historyFilters)
  const [bulkAction, setBulkAction] = useState<'retry' | 'hide' | null>(null)
  const [bulkResult, setBulkResult] = useState<HistoryBatchResult | null>(null)
  const bulkLock = useRef(false)
  useEffect(() => { setBulkResult(null) }, [view, historyFilters])
  const loadSequence = useRef(0)
  const [result, setResult] = useState<IntakePage>({ items: [], page: 1, page_size: 20, total: 0 })
  const totalPages = Math.ceil(result.total / result.page_size)
  const selectedCount = historySelection.value.all ? Math.max(0, result.total - historySelection.value.excluded.length) : historySelection.value.ids.length
  const pageIds = result.items.map((item) => item.id)
  const pageChecked = pageIds.length > 0 && pageIds.every(historySelection.selected)
  const hasSelectedTargets = historySelection.value.all
    ? result.total > pageIds.length || pageIds.some(historySelection.selected)
    : selectedCount > 0
  const [providers, setProviders] = useState<Array<{key:string;label:string}>>(anonymousProviders)
  const [loading, setLoading] = useState(false)
  const [busy, setBusy] = useState(false)
  const [activeDetail, setDetail] = useState<IntakeTask | null>(null)
  const [exitingDetail, setExitingDetail] = useState<IntakeTask | null>(null)
  const [detailArtistName, setDetailArtistName] = useState('')
  const [isSourceTagEditorOpen, setIsSourceTagEditorOpen] = useState(false)
  const previewOrigin = useRef<DOMRect>()
  const [previewIndex, setPreviewIndex] = useState<number | null>(null)
  const [selected, setSelected] = useState<number[]>([])
  const [group, setGroup] = useState(false)
  const [groupManuallyOff, setGroupManuallyOff] = useState(false)
  const [deleteTarget, setDeleteTarget] = useState<number | 'imported' | 'rejected' | null>(null)
  const clearLabel = deleteTarget === 'imported' ? '已导入' : deleteTarget === 'rejected' ? '已拒绝' : ''
  const onUnauthorized = useCallback(() => onNavigate('/login'), [onNavigate])
  const tagSuggestions = useIntakeTagSuggestions(activeDetail, onUnauthorized, onTagsChange, detailArtistName)
  const { selectedTagIds, selectTags } = tagSuggestions

  const load = useCallback(async () => {
    const sequence = ++loadSequence.current
    setLoading(true)
    try {
      {
        const query = new URLSearchParams({ page: String(page), page_size: '20' })
        if (view === 'pending') query.set('status', 'staged')
        if (view === 'history') {
          if (historyFilters.q) query.set('q', historyFilters.q)
          if (historyFilters.status) query.set('status', historyFilters.status)
        }
        if (historyFilters.artist) query.set('artist', historyFilters.artist)
        if (historyFilters.provider) query.set('provider', historyFilters.provider)
        const data = await request<IntakePage>(`/api/intakes?${query}`, { onUnauthorized })
        if (sequence !== loadSequence.current) return
        if (data?.items) {
          setResult(data)
          const lastPage = Math.max(1, Math.ceil(data.total / data.page_size))
          if (page > lastPage) setPage(lastPage)
        }
      }
    } finally { if (sequence === loadSequence.current) setLoading(false) }
  }, [view, page, onUnauthorized, historyFilters])

  useEffect(() => { void request<Array<{key:string;label:string}>>('/api/credentials/providers', { onUnauthorized }).then((items) => { if (items) setProviders([...items, ...anonymousProviders]) }) }, [onUnauthorized])

  useEffect(() => { void load(); return () => { loadSequence.current += 1 } }, [load])
  useEffect(() => {
    const hasActivity = view === 'pending'
      || result.items.some((intake) => activeStatuses.has(intake.status))
    if (!hasActivity) return
    const timer = window.setInterval(() => void load(), 30_000)
    return () => window.clearInterval(timer)
  }, [view, result.items, load])

  useEffect(() => { setPage(1); setBulkResult(null) }, [view])

  const detailSequence = useRef(0)
  useEffect(() => {
    setDetail(null)
    return () => { detailSequence.current += 1 }
  }, [view])

  const closeDetail = () => {
    detailSequence.current += 1
    setExitingDetail(activeDetail)
    setDetail(null)
  }

  const openDetail = async (id: number) => {
    if (busy) return
    const intake = await loadLatestIntake(detailSequence, () =>
      request<IntakeTask>(`/api/intakes/${id}`, { onUnauthorized }))
    if (!intake) return
    setPreviewIndex(null)
    // Freeze the artist name for this review, so background list refreshes cannot reset its tag draft.
    setDetailArtistName(intake.author_name || '')
    setExitingDetail(null)
    setDetail(intake)
    const all = intake.media.map((media) => media.media_index)
    const previous = intake.import_options.selected_media_indexes
    const initial = intake.review_decision ? previous ?? [] : all
    setSelected(initial)
    setGroup(initial.length >= 2 && (intake.import_options.group_mode ?? 'diff') === 'diff')
    setGroupManuallyOff(intake.import_options.group_mode === 'none')
  }

  const updateMediaSelection = (next: number[]) => {
    setSelected(next)
    setGroup(next.length >= 2 && !groupManuallyOff)
  }

  const toggleMedia = (index: number) => {
    updateMediaSelection(selected.includes(index) ? selected.filter((value) => value !== index) : [...selected, index].sort((a, b) => a - b))
  }

  const review = async (decision: 'approve' | 'reject') => {
    if (!activeDetail || busy || quickTag.creating || tagSuggestions.savingTag || (decision === 'approve' && (tagSuggestions.loading || selected.length === 0))) return
    const sequence = ++detailSequence.current
    setBusy(true)
    try {
      const data = await request<IntakeTask>(`/api/intakes/${activeDetail.id}/${decision}`, {
        method: 'POST',
        timeoutMs: decision === 'approve' ? 0 : undefined,
        headers: decision === 'approve' ? { 'Content-Type': 'application/json' } : undefined,
        body: decision === 'approve' ? JSON.stringify({
          selected_media_indexes: selected,
          create_diff_group: group && selected.length >= 2,
          selected_tag_ids: selectedTagIds
        }) : undefined,
        onUnauthorized
      })
      if (!data) {
        const latest = await request<IntakeTask>(`/api/intakes/${activeDetail.id}`, { onUnauthorized })
        if (latest && sequence === detailSequence.current) setDetail(latest)
        await load()
        return
      }
      if (sequence === detailSequence.current) {
        setPreviewIndex(null)
        closeDetail()
      }
      toast(decision === 'approve' ? '导入完成。' : '已拒绝此链接。', { type: 'success' })
      await load()
    } finally { setBusy(false) }
  }

  const actOnIntake = async (id: number, action: 'retry' | 'reopen-review', restoreHidden = false) => {
    const sequence = ++detailSequence.current
    setBusy(true)
    try {
      const data = await request<IntakeTask>(`/api/intakes/${id}/${action}${restoreHidden ? '?restore_hidden=true' : ''}`, {
        method: 'POST', timeoutMs: 0, onUnauthorized
      })
      if (!data) {
        if (activeDetail?.id === id) {
          const latest = await request<IntakeTask>(`/api/intakes/${id}`, { onUnauthorized })
          if (latest && sequence === detailSequence.current) setDetail(latest)
        }
        await load()
        return
      }
      const message = action === 'retry'
        ? data.status === 'imported' ? '导入完成。' : '已重新加入下载队列。'
        : data.status === 'staged' ? '已返回待确认。' : '暂存文件不完整，已重新排队解析。'
      toast(message, { type: 'success' })
      if (action === 'reopen-review') historySelection.clear()
      if (activeDetail?.id === id && sequence === detailSequence.current) {
        setDetail(data)
        if (action === 'reopen-review') {
          const indexes = data.media.map((media) => media.media_index)
          setSelected(indexes)
          setGroup(indexes.length >= 2)
          setGroupManuallyOff(false)
        }
      }
      await load()
    } finally { setBusy(false) }
  }

  const hideHistory = async () => {
    if (deleteTarget === null) return
    setBusy(true)
    try {
      const data = deleteTarget === 'rejected'
        ? await request<HistoryBatchResult>('/api/intakes/batch/hide', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ mode: 'filter', filter: { status: 'rejected' } }), onUnauthorized
        })
        : await request<{ deleted_count: number }>(
          deleteTarget === 'imported' ? '/api/intakes/imported' : `/api/intakes/${deleteTarget}`,
          { method: 'DELETE', expect: deleteTarget === 'imported' ? 'json' : 'none', onUnauthorized }
        )
      if (!data) return
      toast(clearLabel ? `已清除${clearLabel}历史。` : '已隐藏此条历史。', { type: 'success' })
      historySelection.clear()
      setBulkResult(null)
      setDeleteTarget(null)
      await load()
    } finally { setBusy(false) }
  }

  const runBatch = async () => {
    if (!bulkAction || bulkLock.current || !hasSelectedTargets) return
    bulkLock.current = true
    setBusy(true)
    try {
      const response = await request<HistoryBatchResult>(`/api/intakes/batch/${bulkAction}`, {
        method: 'POST', timeoutMs: 0, headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(historySelection.payload()), onUnauthorized
      })
      if (!response) return
      setBulkResult(response)
      historySelection.retainFailures(response.failures.map((failure) => failure.id))
      setBulkAction(null)
      toast(`${bulkAction === 'retry' ? '重试已提交' : '已隐藏'} ${response.success_count} 条，跳过 ${response.skipped_count} 条，失败 ${response.failures.length} 条。`, { type: response.failures.length ? 'warning' : 'success' })
      await load()
    } finally { bulkLock.current = false; setBusy(false) }
  }

  const manual = useManualIntake(onUnauthorized, load)

  const closeManual = () => {
    detailSequence.current += 1
    manual.close()
  }

  const isEmpty = result.items.length === 0 && !loading

  const collectionTools = <>
    <Button disabled={busy} variant="primary" onClick={manual.show}>添加链接</Button>
    <Button disabled={busy} variant="neutral" onClick={() => onNavigate('/settings')}>管理平台连接</Button>
    <Button disabled={busy} variant="neutral" status={loading ? 'loading' : 'normal'} onClick={() => void load()}>刷新</Button>
  </>

  const detail = activeDetail ?? exitingDetail
  return <section className={`home__panel home__panel--intakes${isEmpty ? ' home__panel--list-empty' : ''}`}>
    <div className="home__intakes-dashboard">
      <PageHeaderActions>
        {view === 'history' ? <form className="home__intake-history-search" onSubmit={(event) => {
          event.preventDefault()
          setHistoryFilters((prev) => ({ ...prev, q: searchInput.trim() }))
          setPage(1)
        }}>
          <InputField disabled={busy} value={searchInput} onChange={(event) => setSearchInput(event.target.value)}
            ariaLabel="搜索导入历史" placeholder="搜索标题、作品 ID 或链接" />
          <Button variant="primary" disabled={busy} type="submit">搜索</Button>
        </form> : <form className="home__intake-history-filters" onSubmit={(event) => {
          event.preventDefault()
          setHistoryFilters((prev) => ({ ...prev, artist: artistInput.trim() }))
          setPage(1)
        }}>
          <InputField disabled={busy} value={artistInput} ariaLabel="筛选画师" placeholder="画师名称或 ID" onChange={(event) => setArtistInput(event.target.value)} />
          <SelectField disabled={busy} leftText="平台" mode="single" value={historyFilters.provider || 'all'}
            options={[{ key: 'all', label: '全部平台' }, ...providers.map((p) => ({ key: p.key, label: p.label }))]}
            onChange={(value) => { setHistoryFilters((prev) => ({ ...prev, provider: value === 'all' ? '' : String(value) })); setPage(1) }} />
          <Button variant="primary" disabled={busy} type="submit">筛选</Button>
          <Button variant="neutral" disabled={busy} onClick={() => { setSearchInput(''); setArtistInput(''); setHistoryFilters({ q: '', status: '', artistId: '', artist: '', provider: '' }); setPage(1) }}>清空筛选</Button>
          <span className="home__intake-history-count" role="status">{loading ? '查询中…' : `共 ${result.total} 条记录`}</span>
        </form>}
        {view === 'history' ? <>
          <Button variant="neutral" disabled={busy} aria-expanded={showTools} onClick={() => setShowTools(!showTools)}>
            筛选与更多{filterCount ? `（${filterCount}）` : ''}
          </Button>
          <Button variant="neutral" disabled={busy} onClick={() => setDeleteTarget('imported')}>清除已导入</Button>
          <Button variant="neutral" disabled={busy} onClick={() => setDeleteTarget('rejected')}>清除已拒绝</Button>
          <span className="home__intake-history-count" role="status">{loading ? '查询中…' : `共 ${result.total} 条记录`}</span>
        </> : collectionTools}
      </PageHeaderActions>
      <section className={`home__intakes-block${isEmpty ? ' home__list-block--empty' : ''}`}>
        {view === 'history' && showTools ? <div className="home__intake-bulk-bar">
          <form className="home__intake-table-filters" onSubmit={(event) => {
            event.preventDefault()
            setHistoryFilters((prev) => ({ ...prev, artist: artistInput.trim() }))
            setPage(1)
          }}>
            <InputField disabled={busy} value={artistInput} ariaLabel="筛选画师" placeholder="画师名称或 ID" onChange={(event) => setArtistInput(event.target.value)} />
            <Button variant="neutral" disabled={busy} type="submit">筛选</Button>
            <SelectField disabled={busy} leftText="平台" mode="single" value={historyFilters.provider || 'all'}
              options={[{ key: 'all', label: '全部平台' }, ...providers.map((p) => ({ key: p.key, label: p.label }))]}
              onChange={(value) => { setHistoryFilters((prev) => ({ ...prev, provider: value === 'all' ? '' : String(value) })); setPage(1) }} />
            <SelectField disabled={busy} leftText="状态" mode="single" value={historyFilters.status || 'all'}
              options={[{ key: 'all', label: '全部状态' }, ...Object.entries(statusLabel)
                .filter(([key]) => key !== 'before_start').map(([key, label]) => ({ key, label }))]}
              onChange={(value) => { setHistoryFilters((prev) => ({ ...prev, status: value === 'all' ? '' : String(value) })); setPage(1) }} />
            <Button variant="neutral" disabled={busy} onClick={() => { setSearchInput(''); setArtistInput(''); setHistoryFilters({ q: '', status: '', artistId: '', artist: '', provider: '' }); setPage(1) }}>清空筛选</Button>
          </form>
          {collectionTools}
        </div> : null}
        {view === 'history' && (selectedCount > 0 || historySelection.value.all) ? <div className="home__intake-bulk-bar">
          <Button variant="neutral" disabled={busy || loading || !result.total} onClick={historySelection.selectAll}>全选筛选结果（{result.total}）</Button>
          <span role="status">{historySelection.value.all ? `已选当前筛选全部记录${historySelection.value.excluded.length ? `，排除 ${historySelection.value.excluded.length} 条` : ''}` : `已选 ${selectedCount} 条`}</span>
          <Button variant="neutral" disabled={busy || (!historySelection.value.all && !selectedCount)} onClick={historySelection.clear}>取消选择</Button>
          <div className="home__intake-bulk-actions">
            <Button variant="primary" disabled={busy || loading || !hasSelectedTargets} onClick={() => setBulkAction('retry')}>批量重试</Button>
            <Button variant="neutral" disabled={busy || loading || !hasSelectedTargets} onClick={() => setBulkAction('hide')}>批量隐藏</Button>
          </div>
        </div> : null}
        {view === 'history' && bulkResult ? <div className="home__intake-bulk-result" role="status">
          成功 {bulkResult.success_count} 条 · 跳过 {bulkResult.skipped_count} 条 · 失败 {bulkResult.failures.length} 条
          {bulkResult.failures.length ? <details><summary>查看失败原因（失败项已保留选择）</summary>{bulkResult.failures.map((failure) => <p key={failure.id}>#{failure.id}：{failure.error}</p>)}</details> : null}
        </div> : null}

        <>
            {result.items.length === 0 && !loading ? <EmptyState kind={historyFilters.artist || historyFilters.provider || (view === 'history' && (historyFilters.q || historyFilters.status)) ? 'search' : view === 'pending' ? 'collection' : 'history'} message={historyFilters.artist || historyFilters.provider || (view === 'history' && (historyFilters.q || historyFilters.status)) ? '没有符合筛选条件的记录' : view === 'pending' ? '暂无待确认内容' : '暂无历史记录'} /> : null}
            {view === 'pending' && result.items.length > 0 ? <IntakePendingCards items={result.items} busy={busy}
              formatTime={formatTime} onReview={(id) => void openDetail(id)} /> : view === 'history' && result.items.length > 0 ? (
            <div className="home__intakes-table-wrap"><table className="home__intakes-table">
              <thead><tr>
                <th className="home__intake-selection-cell">
                  <Checkbox checked={pageChecked} indeterminate={!pageChecked && pageIds.some(historySelection.selected)}
                    disabled={busy || loading} aria-label="全选本页" onChange={(checked) => historySelection.toggle(pageIds, checked)} />
                </th>
                <th>来源内容</th><th>状态</th><th>媒体</th><th>发布时间</th><th>结果</th><th>操作</th>
              </tr></thead>
              <tbody>{result.items.map((intake) => <tr key={intake.id} className={historySelection.selected(intake.id) ? 'is-selected' : undefined}>
                <td className="home__intake-selection-cell"><Checkbox checked={historySelection.selected(intake.id)}
                  aria-label={`选择历史记录：${intakeTitle(intake)}`} disabled={busy || loading}
                  onChange={(checked) => historySelection.toggle([intake.id], checked)} /></td>
                <td><strong>{intakeTitle(intake)}</strong><a href={intake.source_url} target="_blank" rel="noreferrer">{intake.source_url}</a><span>{intake.provider} · {intake.author_name || '来源名称待获取'}</span></td>
                <td><em className={`home__intake-status is-${intake.status}`}>{statusLabel[intake.status] || intake.status}</em>{intake.error || intake.blocked_reason ? <small>{intake.error || intake.blocked_reason}</small> : null}</td>
                <td>{intake.media_count == null ? '待解析' : `${intake.media.filter((media) => ['staged', 'imported', 'skipped'].includes(media.status)).length} / ${intake.media_count} 张已获取`}</td>
                <td>{formatTime(intake.source_published_at)}</td>
                <td>{intake.media.filter((media) => media.item_id != null).length} 张已入库</td>
                <td><div className="home__intake-actions">
                  <Button variant="neutral" onClick={() => void openDetail(intake.id)}>{intake.status === 'staged' ? '确认' : '详情'}</Button>
                  {intake.status === 'rejected' ? <Button variant="neutral" disabled={busy} onClick={() => void actOnIntake(intake.id, 'reopen-review')}>恢复</Button> : null}
                  {intake.status === 'failed' ? <Button variant="neutral" status={busy ? 'disabled' : 'normal'} onClick={() => void actOnIntake(intake.id, 'retry')}>重试</Button> : null}
                  {['imported', 'rejected', 'failed'].includes(intake.status) ? <Button variant="neutral" onClick={() => setDeleteTarget(intake.id)}>隐藏</Button> : null}
                </div></td>
              </tr>)}</tbody>
            </table></div>
            ) : null}
            {totalPages > 1 ? <div className="home__intake-pagination">
              {view === 'pending' ? (
                <Pagination page={page} totalPages={totalPages} onPageChange={setPage} label="待确认分页" />
              ) : <>
                <Button variant="neutral" status={page <= 1 ? 'disabled' : 'normal'} onClick={() => setPage(page - 1)}>上一页</Button>
                <span>第 {page} / {totalPages} 页</span>
                <Button variant="neutral" status={page >= totalPages ? 'disabled' : 'normal'} onClick={() => setPage(page + 1)}>下一页</Button>
              </>}
            </div> : null}
        </>
      </section>
    </div>

    <div aria-hidden={previewIndex !== null || isSourceTagEditorOpen || undefined}
      className={`home__intake-detail ${detail?.media.length === 1 ? 'home__intake-detail--single' : detail?.media.length === 2 ? 'home__intake-detail--pair' : ''}`}>
    <Dialog open={manual.open && !activeDetail} title="添加待爬取链接" onClose={() => { if (!manual.saving) closeManual() }}
      closeOnEsc={!manual.saving} closeOnOverlay={!manual.saving}
      actions={[
        { key: 'close', label: '关闭', variant: 'neutral', status: manual.saving ? 'disabled' : 'normal', onClick: closeManual },
        { key: 'add', label: '加入队列', variant: 'primary', status: manual.saving ? 'loading' : manual.canSubmit ? 'normal' : 'disabled', onClick: () => void manual.submit() }
      ]}>
      <div className="home__manual-intake-form">
        <label className="home__manual-intake-label" htmlFor="manual-intake-links">作品、帖子或图片链接</label>
        <p className="home__settings-note" id="manual-intake-hint">支持 Pixiv 作品、X 图片帖、B 站动态和图片直链。可省略 https://，建议每行一条，每批最多 {manual.maxLinks} 条。</p>
        <div className={`input-field${manual.saving ? ' input-field--disabled' : ''}`}>
          <textarea className="input-field__control home__manual-intake-links" id="manual-intake-links"
            aria-describedby="manual-intake-hint manual-intake-count"
            aria-invalid={manual.limitExceeded || Boolean(manual.result?.invalid)}
            rows={7} value={manual.text} disabled={manual.saving} spellCheck={false}
            placeholder={'pixiv.net/artworks/12345\nx.com/example/status/12345\nt.bilibili.com/12345'}
            onChange={(event) => manual.edit(event.target.value)} />
          <span className="input-field__line" />
        </div>
        <p className={manual.limitExceeded ? 'input-field__message' : 'home__settings-note'} id="manual-intake-count">
          {manual.limitExceeded ? `已粘贴 ${manual.linkCount} 条，请分批提交。` : `${manual.linkCount} / ${manual.maxLinks} 条`}
        </p>
        {manual.needsPixivCredential && <>
          <span className="home__manual-intake-label">平台凭据</span>
          <SelectField mode="single" leftText="Pixiv" value={manual.credential} disabled={manual.saving || manual.loading || manual.credentials.length === 0}
            placeholder={manual.loading ? '加载中…' : '请选择平台凭据'} options={manual.credentials.map((item) => ({ key: item.id, label: item.display_name + (item.is_default ? '（默认）' : '') }))}
            onChange={(value) => manual.setCredential(String(value))} />
        </>}
        {manual.error ? <p className="input-field__message" role="alert">{manual.error}</p> :
          manual.needsPixivCredential && !manual.loading && manual.credentials.length === 0 ? <p className="home__settings-note">请先在设置中添加 Pixiv 平台凭据。</p> : null}
        {manual.result ? <div className="home__settings-note" role="status">
          <p>已加入 {manual.result.added} 条 · 已有 {manual.result.existing} 条 · 本批重复 {manual.result.duplicate} 条 · 无效 {manual.result.invalid} 条</p>
          {manual.result.invalid > 0 && <p>无效链接已保留在输入框中，可以修正后重新提交。</p>}
          {manual.result.records.length > 0 && <details>
            <summary>查看收集记录（{manual.result.records.length}）</summary>
            <ul>{manual.result.records.map((record) => <li key={record.id}>
              {record.status === 'added' ? '已加入' : `已有 · ${statusLabel[record.intake_status] || record.intake_status}`} · {record.link}{' '}
              <Button variant="neutral" onClick={() => void openDetail(record.id)}>查看 #{record.id}</Button>
            </li>)}</ul>
          </details>}
        </div> : null}
      </div>
    </Dialog>
    <Dialog open={activeDetail !== null} onExited={() => setExitingDetail(null)} title={detail?.status === 'staged' && !detail.review_decision ? '确认导入内容' : '内容详情'} size="xl"
      closeOnEsc={previewIndex === null && !isSourceTagEditorOpen} closeOnOverlay={previewIndex === null && !isSourceTagEditorOpen}
      onClose={() => !busy && !quickTag.creating && !tagSuggestions.savingTag && !isSourceTagEditorOpen && closeDetail()} footer={detail ? <footer className="k-dialog__footer">
        {detail.status === 'staged' && !detail.review_decision ? <>
          <Button variant="neutral" status={busy || quickTag.creating || tagSuggestions.savingTag ? 'disabled' : 'normal'} onClick={() => void review('reject')}>拒绝整个链接</Button>
          <Button variant="primary" status={busy ? 'loading' : selected.length && !quickTag.creating && !tagSuggestions.savingTag && !tagSuggestions.loading ? 'normal' : 'disabled'} onClick={() => void review('approve')}>确认导入 {selected.length} 张</Button>
        </> : detail.status === 'rejected' && !detail.history_hidden ?
          <Button variant="primary" status={busy ? 'loading' : 'normal'} onClick={() => void actOnIntake(detail.id, 'reopen-review')}>恢复</Button>
          : detail.status === 'failed' ? <>
          {!detail.history_hidden && detail.review_decision === 'approved' && detail.media.every((media) => media.item_id == null)
            ? <Button variant="neutral" status={busy ? 'disabled' : 'normal'} onClick={() => void actOnIntake(detail.id, 'reopen-review')}>重新审核</Button> : null}
          <Button variant="primary" status={busy ? 'loading' : 'normal'} onClick={() => void actOnIntake(detail.id, 'retry', detail.history_hidden)}>{detail.history_hidden ? '恢复到历史并重试' : '重试'}</Button>
        </> : <Button variant="neutral" onClick={closeDetail}>关闭</Button>}
      </footer> : undefined}>
      {detail ? <div className="home__intake-review">
        <div className="home__intake-review-summary">
          <div className="home__intake-review-heading">
            <strong title={intakeTitle(detail)}>{intakeTitle(detail)}</strong>
            <a href={detail.source_url} target="_blank" rel="noreferrer" aria-label="打开来源页面" title="打开来源页面">↗</a>
          </div>
          <span className="home__intake-review-meta">{detail.provider} · {statusLabel[detail.status] || detail.status} · {detail.media_count ?? detail.media.length} 张</span>
        </div>

        <div className="home__intake-review-toolbar">
          <strong>{selected.length} / {detail.media.length} 张已选择</strong>
          {detail.status === 'staged' && !detail.review_decision ? <div>
            <Button variant="neutral" status={busy ? 'disabled' : 'normal'} onClick={() => updateMediaSelection(detail.media.map((media) => media.media_index))}>全选</Button>
            <Button variant="neutral" status={busy ? 'disabled' : 'normal'} onClick={() => updateMediaSelection([])}>清空</Button>
          </div> : null}
          {detail.status === 'staged' && !detail.review_decision ? <Switch className="home__intake-group-choice"
            title={selected.length >= 2 ? '首图自动使用页码最小的图片。' : '至少选择两张图片后可创建差分组。'}
            checked={group && selected.length >= 2} disabled={busy || selected.length < 2}
            onChange={(checked) => { setGroup(checked); setGroupManuallyOff(!checked) }}
            label="创建差分组" /> : null}
        </div>

        <IntakeSourceTags key={`${detail.id}:${detail.status}:${detail.review_decision}`}
          artistName={detail.status === 'staged' && !detail.review_decision ? detailArtistName : ''}
          terms={tagSuggestions.terms} matches={tagSuggestions.matches}
          loading={tagSuggestions.loading} error={tagSuggestions.error}
          editable={detail.status === 'staged' && !detail.review_decision}
          disabled={busy || quickTag.creating} savingTag={tagSuggestions.savingTag} tagTree={tagTree}
          selectedTagIds={selectedTagIds} onRematch={tagSuggestions.rematch}
          onAddSuggestions={tagSuggestions.addSuggestions} onAppendAlias={tagSuggestions.appendAlias} onCreateTag={tagSuggestions.createTag} onEditorOpenChange={setIsSourceTagEditorOpen} />
        {detail.status === 'staged' && !detail.review_decision ? <div className="home__intake-tags">
          <SelectField
            leftText="导入标签"
            onCreate={async (name) => {
              const id = await quickTag.create(name)
              if (id) tagSuggestions.rematch()
              return id
            }}
            options={markArtistTagOptions(toTagOptions(tagTree), detailArtistName, tagSuggestions.matches)}
            value={selectedTagIds.map(String)}
            mode="multiple"
            onChange={(next: SelectFieldValue) => {
              const values = Array.isArray(next) ? next : next ? [next] : []
              selectTags(values.map(Number).filter(Number.isFinite))
            }}
            disabled={busy || tagSuggestions.loading || tagSuggestions.savingTag || quickTag.creating}
            placeholder="选择或新建标签（可选）"
            searchPlaceholder="搜索标签"
          />
        </div> : null}

        {detail.review_decision && detail.import_options.selected_tag_ids?.length ? <p>
          导入标签：{detail.import_options.selected_tag_ids.map((id) => {
            const path = findTagPath(tagTree, id)
            return path[path.length - 1]?.name ?? `#${id}（当前不可用）`
          }).join('、')}
        </p> : null}
        {detail.error ? <p className="home__intake-review-error">{detail.error}</p> : null}
        <div className="home__intake-media-grid">{detail.media.map((media) => {
          const checked = selected.includes(media.media_index)
          const canSelect = detail.status === 'staged' && !detail.review_decision
          return <article key={media.media_index} className={`home__intake-media-card ${canSelect && checked ? 'is-selected' : ''}`}>
            <div className="home__intake-media-card-image">
              <button type="button" className="home__intake-media-open" disabled={busy || !media.staging_path}
                aria-label={`查看第 ${media.media_index + 1} 张大图`} onClick={(event) => {
                  previewOrigin.current = event.currentTarget.getBoundingClientRect()
                  setPreviewIndex(media.media_index)
                }}>
                {media.staging_path ? <img src={`/api/intakes/${detail.id}/media/${media.media_index}/preview`} alt={`第 ${media.media_index + 1} 张`} loading="lazy" /> : <span>尚无预览</span>}
              </button>
              {canSelect ? <Checkbox className="home__intake-media-select" checked={checked} disabled={busy}
                onChange={() => toggleMedia(media.media_index)} aria-label={`选择第 ${media.media_index + 1} 张`} /> : null}
              <span className="home__intake-media-index">{String(media.media_index + 1).padStart(2, '0')}</span>
            </div>
            {media.error || media.item_id ? <div className="home__intake-media-card-body">
              {media.error ? <small>{media.error}</small> : null}
              {media.item_id ? <a href={`/pictures/${media.item_id}`} onClick={(event) => navigateInternalLink(event, `/pictures/${media.item_id}`, onNavigate)}>查看图片 #{media.item_id}</a> : null}
            </div> : null}
          </article>
        })}</div>
      </div> : null}
    </Dialog>
    </div>

    {activeDetail ? <IntakeMediaPreview motionOrigin={previewOrigin.current} intake={activeDetail} currentIndex={previewIndex}
      selected={selected} disabled={busy} onNavigate={setPreviewIndex} onToggle={toggleMedia}
      onClose={() => setPreviewIndex(null)} /> : null}

    <Dialog open={bulkAction !== null} title={bulkAction === 'retry' ? '批量重试历史记录' : '批量隐藏历史记录'}
      onClose={() => !busy && setBulkAction(null)} closeOnEsc={!busy} closeOnOverlay={!busy}
      description={`${historySelection.value.all ? '将处理执行时所有符合当前筛选条件的记录（跨所有分页），保留手动排除项。' : `将处理已勾选的 ${selectedCount} 条记录。`}${bulkAction === 'retry' ? '仅重试失败记录，其他状态自动跳过。下载重试等待后台周期，已批准的入库失败会直接重试。' : '仅隐藏已导入、已拒绝和失败记录，其他状态自动跳过。隐藏保留来源去重数据和已入库图片。'}`}
      actions={[
        { key: 'cancel', label: '取消', variant: 'neutral', status: busy ? 'disabled' : 'normal', onClick: () => setBulkAction(null) },
        { key: 'execute', label: bulkAction === 'retry' ? '确认重试' : '确认隐藏', variant: 'primary', status: busy ? 'loading' : 'normal', onClick: () => void runBatch() }
      ]} />

    <Dialog open={deleteTarget !== null} title={clearLabel ? `清除全部${clearLabel}历史` : '隐藏历史记录'}
      description={clearLabel
        ? `将隐藏全部${clearLabel}记录，不受当前筛选限制。已入库图片和去重记录会保留。${deleteTarget === 'rejected' ? '清除后无法从历史页恢复这些记录。' : ''}`
        : '仅从列表隐藏这条记录。已入库图片和去重记录会保留。'}
      onClose={() => !busy && setDeleteTarget(null)}
      actions={[
        { key: 'cancel', label: '取消', variant: 'neutral', onClick: () => setDeleteTarget(null) },
        { key: 'hide', label: clearLabel ? '清除' : '隐藏', variant: 'danger', status: busy ? 'loading' : 'normal', onClick: () => void hideHistory() }
      ]} />
  </section>
}
