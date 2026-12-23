import { useRef, useState } from 'react'
import Button from '../../../component/button'
import Radio from '../../../component/radio'
import Dialog from '../../../component/dialog'
import Loading from '../../../component/loading'
import EmptyState from '../../../component/empty-state'
import { useContextMenu } from '../../../component/context-menu'
import { useSimilarImages } from '../hooks/useSimilarImages'
import type { Match, Operation, Target } from '../hooks/useSimilarImages'
import { formatBinarySize } from '../utils'
import PageHeaderActions from './PageHeaderActions'
import './SimilarSection.css'

const labels: Record<Operation, string> = {
  keep: '只保留一张', combine: '合并图片', create: '创建差分组', assign: '移入差分组',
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
    <div className="similar-tools">
      <Radio ariaLabel="对比方式" value={mode} onChange={setMode} options={[{ key: 'both', label: '并排' }, { key: '0', label: 'A' }, { key: '1', label: 'B' }]} />
      <input type="range" min="1" max="5" step=".1" aria-label="同步放大" value={zoom} onChange={e => setZoom(Number(e.target.value))} />
      <Button variant="neutral" onClick={() => { setPan([0, 0]); setZoom(1) }}>复位</Button>
    </div>
    <div className="similar-compare">{items.map((item, index) =>
      <div key={item.id} hidden={mode !== 'both' && mode !== String(index)}>
        <div className="similar-viewport" onPointerDown={e => {
          e.currentTarget.setPointerCapture(e.pointerId)
          drag.current = [e.clientX - pan[0], e.clientY - pan[1]]
        }} onLostPointerCapture={() => { drag.current = undefined }} onPointerMove={e => {
          if (drag.current) setPan([e.clientX - drag.current[0], e.clientY - drag.current[1]])
        }}>
          <img draggable={false} src={`/api/item/detail/${item.id}`} alt={`图片 ${item.id}`} style={{ transform: `translate(${pan[0]}px,${pan[1]}px) scale(${zoom})` }} />
        </div>
        <small>{index ? 'B' : 'A'} · #{item.id} · {info(item)}</small>
      </div>)}</div>
  </Dialog>
}

type Props = { reference?: number; manage: boolean; onNavigate: (path: string) => void }
export default function SimilarSection({ reference, manage, onNavigate }: Props) {
  const { filter, data, change, error, busy, submit } = useSimilarImages(reference, onNavigate)
  const { openMenu } = useContextMenu()
  const [size, setSize] = useState(188)
  const [selection, select] = useState({ group: -1, anchor: 0, ids: [] as number[] })
  const [expanded, expand] = useState<number[]>([])
  const [compare, setCompare] = useState<Match[]>()
  const [pending, setPending] = useState<Target>()
  const [failure, setFailure] = useState('')
  const body = useRef<HTMLDivElement>(null)
  const reset = () => { select({ group: -1, anchor: 0, ids: [] }); expand([]) }
  const refresh = (next: Parameters<typeof change>[0]) => { reset(); change(next); body.current?.scrollTo(0, 0) }
  const plan = (action: Operation, items: Match[]) => {
    if (!data) return
    const choices = action === 'merge' ? items.filter(i => i.cover) : items
    setFailure('')
    setPending({ action, items, primary: choices.reduce((min, i) => Math.min(min, idOf(i)), Infinity), revision: data.revision, minimum: filter.minimum })
  }
  const pages = Math.max(1, Math.ceil((data?.total ?? 0) / 20))
  const destructive = pending && ['keep', 'combine', 'delete'].includes(pending.action)
  return <section className="similar">
    <PageHeaderActions>
      {reference && <Button variant="neutral" onClick={() => onNavigate('/similar')}>全部集合</Button>}
      <Button variant="neutral" onClick={() => refresh({})}>刷新</Button>
    </PageHeaderActions>
    <div className="similar-tools">
      <Radio ariaLabel="处理状态" options={[{ key: 'active', label: '待处理' }, { key: 'ignored', label: '已忽略' }]} value={filter.ignored ? 'ignored' : 'active'} onChange={v => refresh({ ignored: v === 'ignored' })} />
      {(!filter.ignored || reference) && <Radio ariaLabel="最低相似程度" options={[{ key: '70', label: '全部' }, { key: '85', label: '高及以上' }, { key: '95', label: '极高' }]} value={String(filter.minimum)} onChange={v => refresh({ minimum: Number(v) })} />}
      {!filter.ignored && !reference && <Radio ariaLabel="排序" options={[{ key: 'score', label: '相似度' }, { key: 'recent', label: '最近发现' }]} value={filter.recent ? 'recent' : 'score'} onChange={v => refresh({ recent: v === 'recent' })} />}
      <input type="range" aria-label="预览大小" min="116" max="340" value={size} onChange={e => setSize(Number(e.target.value))} />
    </div>
    {data && <div className="similar-meta">
      {reference && <strong>参考图 #{reference} · </strong>}{data.total} {reference || filter.ignored ? '对' : '组'}　已分析 {data.stats[1]} / {data.stats[0]}
      {data.waiting_snapshots > 0 && ` · ${data.waiting_snapshots} 张等待缩略图`}
      {data.failed_snapshots > 0 && ` · ${data.failed_snapshots} 张缩略图生成失败`}
      {data.stats[2] > 0 && ` · ${data.stats[2]} 张解码失败待重试`}
      {data.stats[1] + data.failed_snapshots < data.stats[0] && ' · 分析未完成，结果可能不全'}
    </div>}
    <div className="similar-body" ref={body}>
      {error ? <EmptyState kind="search" message={error} action={<Button onClick={() => refresh({ page: filter.page })}>重新加载</Button>} />
        : !data ? <Loading variant="centered" message="正在查找相似图片" />
        : !data.groups.length ? <EmptyState kind="search" message={filter.ignored ? '没有已忽略的匹配' : '当前范围暂无相似图片'} />
        : data.groups.map(({ items, score }, group) => {
          const selected = selection.group === group ? items.filter(i => selection.ids.includes(i.id)) : []
          const choose = (next: Match[], anchor = 0) => select({ group, ids: next.map(i => i.id), anchor })
          const actions = (targets: Match[]) => {
            const groups = targets.filter(i => i.cover).length
            const entries: { key: string; label: string; onClick: () => void; danger?: boolean }[] = []
            const add = (op: Operation, danger = false) => entries.push({ key: op, label: labels[op], onClick: () => plan(op, targets), danger })
            if (targets.length === 2) entries.push({ key: 'compare', label: '对比', onClick: () => setCompare(targets) })
            if (manage && !filter.ignored) {
              if (targets.length >= 2) {
                if (!groups) { add('create'); add('combine', true) }
                else if (groups >= 2) add('merge')
                else add('assign')
              } else if (targets.length === 1 && !groups) add('delete', true)
            }
            return entries
          }
          const all = expanded.includes(group)
          return <article key={group} className="similar-set">
            <div className="similar-tools">
              <strong>{items.length} 个对象</strong>
              {score > 0 && <span>最高相似程度 · {level(score)}</span>}
              <Button variant="neutral" onClick={() => choose(selected.length === items.length ? [] : items)}>{selected.length === items.length ? '取消全选' : '全选'}</Button>
              {actions(selected.length ? selected : items.length === 2 ? items : []).map(a => <Button key={a.key} variant="neutral" onClick={a.onClick}>{a.label}</Button>)}
              {manage && !filter.ignored && !reference && items.every(i => !i.cover) && <Button variant="neutral" onClick={() => plan('keep', items)}>只保留一张</Button>}
              {manage && <Button variant="neutral" onClick={() => plan(filter.ignored ? 'restore' : reference ? 'ignore_pair' : 'ignore', items)}>{filter.ignored ? '恢复匹配' : reference ? '忽略此对' : '忽略集合'}</Button>}
            </div>
            <div className="similar-grid" style={{ gridTemplateColumns: `repeat(auto-fill,minmax(min(100%,${size}px),1fr))` }}>
              {items.slice(0, all ? undefined : 16).map((item, index) => <button key={item.id} className="similar-item"
                aria-pressed={selected.includes(item)}
                onClick={e => {
                  if (e.shiftKey && selection.group === group && selected.length) choose(items.slice(Math.min(index, selection.anchor), Math.max(index, selection.anchor) + 1), selection.anchor)
                  else if (e.ctrlKey || e.metaKey) choose(selected.includes(item) ? selected.filter(i => i !== item) : [...selected, item], index)
                  else choose([item], index)
                }}
                onDoubleClick={() => onNavigate(`/pictures/${item.id}`)}
                onContextMenu={e => {
                  const targets = selected.includes(item) ? selected : [item]
                  if (!selected.includes(item)) choose(targets, index)
                  openMenu(e, { items: [
                    { key: 'detail', label: '查看详情', onClick: () => onNavigate(`/pictures/${item.id}`) },
                    { key: 'similar', label: '查找相似图片', onClick: () => onNavigate(`/similar/${item.id}`) },
                    ...actions(targets)
                  ] })
                }}>
                <img loading="lazy" src={`/api/item/snapshot/${item.id}`} alt={`图片 ${item.id}`} />
                {item.cover && <b>差分组 · {item.count}</b>}
                <span>{reference === item.id ? '参考图 ' : ''}#{item.id}</span>
                <small>{info(item)}</small>
              </button>)}
            </div>
            {items.length > 16 && <Button variant="neutral" onClick={() => expand(all ? expanded.filter(v => v !== group) : [...expanded, group])}>{all ? '收起' : `展开其余 ${items.length - 16} 张`}</Button>}
          </article>
        })}
      {data && pages > 1 && <div className="similar-tools">
        <Button variant="neutral" disabled={filter.page === 1} onClick={() => refresh({ page: filter.page - 1, revision: data.revision })}>上一页</Button>
        {filter.page} / {pages}
        <Button variant="neutral" disabled={filter.page >= pages} onClick={() => refresh({ page: filter.page + 1, revision: data.revision })}>下一页</Button>
      </div>}
    </div>
    {compare && <Comparison items={compare} close={() => setCompare(undefined)} />}
    {pending && <Dialog open size="lg" title={labels[pending.action]} onClose={() => { if (!busy) setPending(undefined) }}
      actions={[{ key: 'cancel', label: '取消', variant: 'neutral', status: busy ? 'disabled' : 'normal', onClick: () => setPending(undefined) },
        { key: 'ok', label: '确认', variant: destructive ? 'danger' : 'primary', status: busy ? 'loading' : 'normal', onClick: async () => {
          if (await submit(pending, setFailure)) { reset(); setPending(undefined) }
        } }]}>
      <p>{destructive ? pending.action === 'delete' ? '将此图移入回收站。' : `选择保留图片，其余 ${pending.items.length - 1} 张将移入回收站。${pending.action === 'combine' ? '标签和来源将合并。' : '不合并标签和来源。'}相似链可能包含不同作品，请逐张核对。`
        : pending.action === 'create' || pending.action === 'merge' ? '请选择首图。已有差分组将包含全部成员。'
        : pending.action === 'assign' ? '将普通图片移入所选差分组。'
        : '操作对全库生效，仅改变匹配的显示状态。'}</p>
      <div className="similar-grid">{pending.items.map(i => {
        const preview = ['restore', 'ignore_pair', 'ignore'].includes(pending.action) ? i.id : idOf(i)
        const pick = ['keep', 'combine', 'create'].includes(pending.action) || (pending.action === 'merge' && i.cover)
        return <button className="similar-item" key={i.id} disabled={!pick || busy} aria-pressed={!!pick && idOf(i) === pending.primary}
          onClick={() => setPending({ ...pending, primary: idOf(i) })}>
          <img loading="lazy" src={`/api/item/snapshot/${preview}`} alt="" />
          <span>{i.cover ? '差分组 ' : ''}#{preview}</span>
          {!i.cover && <small>{info(i)}</small>}
        </button>
      })}</div>
      {failure && <p role="alert">{failure}</p>}
    </Dialog>}
  </section>
}
