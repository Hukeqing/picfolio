import { useRef, useState } from 'react'
import Button from '../../../component/button'
import Checkbox from '../../../component/checkbox'
import Pagination from '../../../component/pagination'
import ProgressBar from '../../../component/progress-bar'
import Slider from '../../../component/slider'
import Tag from '../../../component/tag'
import type { ContextMenuItem } from '../../../component/context-menu'
import Radio from '../../../component/radio'
import Dialog from '../../../component/dialog'
import Loading from '../../../component/loading'
import EmptyState from '../../../component/empty-state'
import { useContextMenu } from '../../../component/context-menu'
import { useSimilarImages } from '../hooks/useSimilarImages'
import type { Match, Operation, Target } from '../hooks/useSimilarImages'
import { formatBinarySize, similarityDiffSelection } from '../utils'
import PageHeaderActions from './PageHeaderActions'
import { MediaPreview } from './IntakeMediaPreview'
import './SimilarSection.css'

const labels: Record<Operation, string> = {
  merge_set: '合并整组图片', combine: '合并所选图片', create: '创建差分组', assign: '移入差分组',
  merge: '合并差分组', ignore: '忽略集合', ignore_pair: '忽略此对', restore: '恢复匹配', delete: '移入回收站'
}
const formats = ['', 'JPEG', 'PNG', 'WebP', 'GIF', 'AVIF', 'HEIC', 'PSD']
const level = (score: number) => score >= 95 ? '极高' : score >= 85 ? '高' : '中'
const info = (i: Match) => `${i.width ?? '?'} × ${i.height ?? '?'} · ${formats[i.format]} · ${formatBinarySize(i.bytes)}`
const idOf = (i: Match) => i.cover ?? i.id

function Comparison({ items, close }: { items: Match[]; close: () => void }) {
  const [mode, setMode] = useState('both')
  const [zoom, setZoom] = useState(1)
  const [pan, setPan] = useState([0, 0])
  const drag = useRef<number[]>()
  return <Dialog open title="图片对比" size="xl" onClose={close}>
    <div className="similar-compare-tools">
      <Radio ariaLabel="对比方式" value={mode} onChange={setMode} options={[{ key: 'both', label: '并排' }, { key: '0', label: 'A' }, { key: '1', label: 'B' }]} />
      <Slider min={1} max={5} step={0.1} leftText="同步缩放" value={zoom} onChange={setZoom} formatValue={v => `${Math.round(v * 100)}%`} />
      <Button variant="neutral" onClick={() => { setPan([0, 0]); setZoom(1) }}>复位</Button>
    </div>
    <div className="similar-compare">{items.map((item, index) =>
      <div key={item.id} hidden={mode !== 'both' && mode !== String(index)}>
        <div className="similar-viewport" onPointerDown={e => {
          if (e.button !== 0 || drag.current) return
          e.currentTarget.setPointerCapture(e.pointerId)
          drag.current = [e.clientX - pan[0], e.clientY - pan[1]]
        }} onLostPointerCapture={() => { drag.current = undefined }} onPointerMove={e => {
          if (drag.current && e.currentTarget.hasPointerCapture(e.pointerId)) setPan([e.clientX - drag.current[0], e.clientY - drag.current[1]])
        }}>
          <img draggable={false} src={`/api/item/detail/${item.id}`} alt={`图片 ${item.id}`} style={{ transform: `translate(${pan[0]}px,${pan[1]}px) scale(${zoom})` }} />
        </div>
        <small>{index ? 'B' : 'A'} · #{item.id} · {info(item)}</small>
      </div>)}</div>
  </Dialog>
}

type Props = { onPicturesChanged: () => void; reference?: number; manage: boolean; onNavigate: (path: string) => void }
export default function SimilarSection({ reference, manage, onNavigate, onPicturesChanged }: Props) {
  const { filter, data, change, error, busy, submit, progress, retryStats } = useSimilarImages(reference, onNavigate)
  const { openMenu } = useContextMenu()
  const [showFilters, setShowFilters] = useState(false)
  const [showStats, setShowStats] = useState(false)
  const [size, setSize] = useState(188)
  const [selection, select] = useState({ group: -1, anchor: 0, ids: [] as number[] })
  const [expanded, expand] = useState<number[]>([])
  const [preview, setPreview] = useState<{ group: number; id: number | null; origin: DOMRect }>()
  const previewItems = preview && data?.groups[preview.group]?.items
  const [compare, setCompare] = useState<Match[]>()
  const [pending, setPending] = useState<Target>()
  const [failure, setFailure] = useState('')
  const body = useRef<HTMLDivElement>(null)
  const reset = () => { setPreview(undefined); select({ group: -1, anchor: 0, ids: [] }); expand([]) }
  const toggle = (group: number, id: number, anchor: number) => select(previous => {
    const ids = previous.group === group ? previous.ids : []
    return { group, anchor, ids: ids.includes(id) ? ids.filter(value => value !== id) : [...ids, id] }
  })
  const refresh = (next: Parameters<typeof change>[0]) => { reset(); change(next); body.current?.scrollTo(0, 0) }
  const plan = (action: Operation, items: Match[], preferred?: number) => {
    if (!data) return
    const choices = action === 'merge' ? items.filter(i => i.cover) : items
    setFailure('')
    setPending({ action, items, primary: preferred ?? choices.reduce((min, i) => Math.min(min, idOf(i)), Infinity), revision: data.revision, minimum: filter.minimum })
  }
  const pages = Math.max(1, Math.ceil((data?.total ?? 0) / 20))
  const destructive = pending && ['merge_set', 'combine', 'delete'].includes(pending.action)
  const incomplete = progress && progress.stats[1] < progress.stats[0]
  return <section className="similar">
    <PageHeaderActions>
      <div className="home__page-primary-actions">
        {reference && <Button variant="neutral" onClick={() => onNavigate('/similar')}>全部集合</Button>}
        <Radio ariaLabel="处理状态" options={[{ key: 'active', label: '待处理' }, { key: 'ignored', label: '已忽略' }]}
          value={filter.ignored ? 'ignored' : 'active'} onChange={v => refresh({ ignored: v === 'ignored' })} />
        <Button variant="neutral" disabled={!data && !error} onClick={() => refresh({})}>刷新</Button>
      </div>
    </PageHeaderActions>
    <div className="similar-body" ref={body}>
      <div className="similar-filters">
        <Button className="similar-filter-toggle" variant="neutral" aria-expanded={showFilters}
          onClick={() => setShowFilters(value => !value)}>
          {showFilters ? '收起筛选' : '筛选与显示'}
        </Button>
        <div className="similar-filter-controls" data-expanded={showFilters}>
          {(!filter.ignored || reference) && <Radio ariaLabel="最低相似程度" options={[{ key: '70', label: '全部' }, { key: '85', label: '高及以上' }, { key: '95', label: '极高' }]}
            value={String(filter.minimum)} onChange={v => refresh({ minimum: Number(v) })} />}
          {!filter.ignored && !reference && <Radio ariaLabel="排序" options={[{ key: 'score', label: '相似度' }, { key: 'recent', label: '最近发现' }]}
            value={filter.recent ? 'recent' : 'score'} onChange={v => refresh({ recent: v === 'recent' })} />}
          <Slider leftText="缩略图" min={116} max={340} value={size} onChange={setSize} rightText="px" />
        </div>
        <div className="home__page-metrics">
          {reference && <strong>参考图 #{reference}</strong>}
          {data && <span>{data.total.toLocaleString()} {reference || filter.ignored ? '对' : '组'}</span>}
          <Button variant="neutral" disabled={!data} onClick={() => setShowStats(true)}>
            {incomplete ? '分析未完成' : '分析进度'}
          </Button>
        </div>
      </div>
      {error ? <EmptyState kind="search" message={error} action={<Button onClick={() => refresh({ page: filter.page })}>重新加载</Button>} />
        : !data ? <Loading variant="centered" message="正在查找相似图片" />
        : !data.groups.length ? <EmptyState kind="search" message={filter.ignored ? '没有已忽略的匹配' : '当前范围暂无相似图片'} />
        : <div className="similar-results">
          {data.groups.map(({ items, score }, group) => {
            const selectedIds = new Set(selection.group === group ? selection.ids : [])
            const selected = items.filter(i => selectedIds.has(i.id))
            const choose = (next: Match[], anchor = 0) => select({ group, ids: next.map(i => i.id), anchor })
            const actions = (targets: Match[], includeCompare = false) => {
              const groups = targets.filter(i => i.cover).length
              const entries: { key: string; label: string; onClick: () => void; danger?: boolean }[] = []
              const add = (op: Operation, danger = false) => entries.push({ key: op, label: labels[op], onClick: () => plan(op, targets), danger })
              if (includeCompare && targets.length === 2) entries.push({ key: 'compare', label: '对比', onClick: () => setCompare(targets) })
              if (manage && !filter.ignored) {
                const diff = similarityDiffSelection(items, targets)
                if (diff) {
                  entries.push({
                    key: 'create',
                    label: targets.length === 1 ? `以此图为首图创建差分组（${diff.members.length} 张）` : labels.create,
                    onClick: () => plan('create', diff.members, diff.primary)
                  })
                }
                if (targets.length >= 2) {
                  if (!groups) {
                    add(!reference && targets.length === items.length ? 'merge_set' : 'combine', true)
                  }
                  else if (groups >= 2) add('merge')
                  else add('assign')
                } else if (targets.length === 1 && !groups) add('delete', true)
              }
              return entries
            }
            const all = expanded.includes(group)
            const pair = items.length === 2
            const targets = selected.length ? selected : pair ? items : []
            const options: ContextMenuItem[] = actions(targets)
            if (manage && !filter.ignored && !reference && targets.length < items.length && items.every(i => !i.cover)) {
              options.push({ key: 'merge_set', label: labels.merge_set, danger: true, onClick: () => plan('merge_set', items) })
            }
            if (manage) {
              const op = filter.ignored ? 'restore' : reference ? 'ignore_pair' : 'ignore'
              if (options.length) options.push({ key: 'separator', type: 'separator' })
              options.push({ key: op, label: labels[op], onClick: () => plan(op, items) })
            }
            return <article key={group} className="similar-set">
              <header className="similar-set-header">
                <Checkbox checked={selected.length === items.length} indeterminate={selected.length > 0 && selected.length < items.length}
                  label={selected.length ? `已选 ${selected.length}/${items.length}` : `${items.length} 张`}
                  aria-label={`全选本组 ${items.length} 张图片`} onChange={checked => choose(checked ? items : [])} />
                {score > 0 && <Tag variant={score >= 95 ? 'primary' : 'neutral'}>{pair ? '' : '最高 '}{level(score)}</Tag>}
                <div className="similar-actions">
                  {(pair || targets.length === 2) && <Button variant="neutral" onClick={() => setCompare(pair ? items : targets)}>对比</Button>}
                  {!!options.length && <Button variant="neutral" aria-haspopup={filter.ignored ? 'dialog' : 'menu'}
                    onClick={event => filter.ignored ? plan('restore', items) : openMenu(event, { anchorToTarget: true, items: options })}>{filter.ignored ? '恢复' : '整理'}</Button>}
                </div>
              </header>
              <div className="similar-grid" style={{ gridTemplateColumns: `repeat(auto-fill, min(${size}px, calc(50% - 5px)))` }}>
                {items.slice(0, all ? undefined : 16).map((item, index) => <div key={item.id} className="similar-item" data-selected={selectedIds.has(item.id)}>
                  <button type="button" className="similar-preview" aria-label={`查看图片 #${item.id} 大图`}
                  onClick={e => {
                    if (e.shiftKey && selection.group === group && selected.length) choose(items.slice(Math.min(index, selection.anchor), Math.max(index, selection.anchor) + 1), selection.anchor)
                    else if (e.ctrlKey || e.metaKey || e.shiftKey) toggle(group, item.id, index)
                    else setPreview({ group, id: item.id, origin: e.currentTarget.getBoundingClientRect() })
                  }}
                  onContextMenu={e => {
                    const targets = selectedIds.has(item.id) ? selected : [item]
                    if (!selectedIds.has(item.id)) choose(targets, index)
                    openMenu(e, { items: [
                      { key: 'detail', label: '查看详情', onClick: () => onNavigate(`/pictures/${item.id}`) },
                      ...(!item.cover ? [{ key: 'similar', label: '查找相似图片', onClick: () => onNavigate(`/similar/${item.id}`) }] : []),
                      ...actions(targets, true)
                    ] })
                  }}>
                  <img loading="lazy" src={`/api/item/snapshot/${item.id}`} alt={`图片 ${item.id}`} />
                  {item.cover && <b>差分组 · {item.count}</b>}
                  </button>
                  <Checkbox checked={selectedIds.has(item.id)} label={`${reference === item.id ? '参考图 ' : ''}#${item.id}`}
                    onChange={() => toggle(group, item.id, index)} />
                  <small>{item.width ?? '?'} × {item.height ?? '?'} · {formats[item.format]} · <span>{formatBinarySize(item.bytes)}</span></small>
                </div>)}
              </div>
              {items.length > 16 && <Button variant="neutral" onClick={() => expand(all ? expanded.filter(v => v !== group) : [...expanded, group])}>{all ? '收起' : `展开其余 ${items.length - 16} 张`}</Button>}
            </article>
          })}
        </div>}
      {data && <Pagination page={filter.page} totalPages={pages} label="相似图片分页"
        onPageChange={page => refresh({ page, revision: data.revision })} />}
    </div>
    {preview && previewItems && <MediaPreview key={preview.group} motionOrigin={preview.origin}
      currentIndex={preview.id} selected={selection.group === preview.group ? selection.ids : []}
      images={previewItems.map((item, index) => ({ id: item.id, number: index + 1,
        src: `/api/item/detail/${item.id}`, thumbnail: `/api/item/snapshot/${item.id}` }))}
      canSelect disabled={busy} selectionLabel="选择"
      onToggle={id => toggle(preview.group, id, previewItems.findIndex(item => item.id === id))}
      onNavigate={id => setPreview({ ...preview, id })}
      onClose={() => setPreview({ ...preview, id: null })} />}
    {showStats && data && <Dialog open title="分析进度" size="sm" onClose={() => setShowStats(false)}>
      {progress === undefined ? <Loading variant="centered" message="正在读取分析进度" />
        : progress === null ? <EmptyState kind="search" message="分析进度加载失败" action={<Button onClick={retryStats}>重新加载</Button>} />
        : <>
          <ProgressBar value={progress.stats[1]} max={Math.max(1, progress.stats[0])} label="已分析"
            formatValue={() => `${progress.stats[1].toLocaleString()} / ${progress.stats[0].toLocaleString()}`} />
          <dl className="similar-stats">
            <dt>等待缩略图</dt><dd>{progress.waiting_snapshots} 张</dd>
            <dt>缩略图生成失败</dt><dd>{progress.failed_snapshots} 张</dd>
            <dt>解码失败待重试</dt><dd>{progress.stats[2]} 张</dd>
          </dl>
          {incomplete && <p>部分图片尚未完成分析，结果可能不全。</p>}
        </>}
    </Dialog>}
    {compare && <Comparison items={compare} close={() => setCompare(undefined)} />}
    {pending && <Dialog open size="lg" title={labels[pending.action]} onClose={() => { if (!busy) setPending(undefined) }}
      actions={[{ key: 'cancel', label: '取消', variant: 'neutral', status: busy ? 'disabled' : 'normal', onClick: () => setPending(undefined) },
        { key: 'ok', label: pending.action === 'merge_set' || pending.action === 'combine' ? `合并并移入回收站 ${pending.items.length - 1} 张` : '确认', variant: destructive ? 'danger' : 'primary', status: busy ? 'loading' : 'normal', onClick: async () => {
          if (await submit(pending, setFailure)) {
            if (!['ignore', 'ignore_pair', 'restore'].includes(pending.action)) onPicturesChanged()
            reset()
            setPending(undefined)
          }
        } }]}>
      <p>{destructive ? pending.action === 'delete' ? '将此图移入回收站。' : `当前保留 #${pending.primary}，点击其他图片可更换。其余 ${pending.items.length - 1} 张的标签和来源链接将去重后汇入保留图片，原图移入回收站。相似链可能包含不同作品，请逐张核对。`
        : pending.action === 'create' ? `将以下 ${pending.items.length} 张图片组成差分组，全部保留。当前首图为 #${pending.primary}，点击其他图片可更换。`
        : pending.action === 'merge' ? '请选择首图。已有差分组将包含全部成员。'
        : pending.action === 'assign' ? '将普通图片移入所选差分组。'
        : '操作对全库生效，仅改变匹配的显示状态。'}</p>
      <div className="similar-grid">{pending.items.map(i => {
        const preview = ['restore', 'ignore_pair', 'ignore'].includes(pending.action) ? i.id : idOf(i)
        const pick = ['merge_set', 'combine', 'create'].includes(pending.action) || (pending.action === 'merge' && i.cover)
        return <button className="similar-item" key={i.id} disabled={!pick || busy} aria-pressed={!!pick && idOf(i) === pending.primary}
          onClick={() => setPending({ ...pending, primary: idOf(i) })}>
          <img loading="lazy" src={`/api/item/snapshot/${preview}`} alt="" />
          {pick && preview === pending.primary && <b>{destructive ? '保留' : '首图'}</b>}
          <span>{i.cover ? '差分组 ' : ''}#{preview}</span>
          {!i.cover && <small>{info(i)}</small>}
        </button>
      })}</div>
      {failure && <p role="alert">{failure}</p>}
    </Dialog>}
  </section>
}
