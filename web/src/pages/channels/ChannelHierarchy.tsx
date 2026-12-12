import EmptyState from '../../component/empty-state'
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { ReactNode } from 'react'
import Button from '../../component/button'
import request from '../../utils/request'
import { errorLabel, normalizeCondition, statusLabel } from './types'
import type { Channel, Entity, Page, Room, Subscription, View } from './types'

type Kind = Exclude<View, 'events'>
type Props = {
  channels: Channel[]; loading: boolean; busy: boolean; revision: number
  onNavigate: (path: string) => void
  onOpen: (kind: Kind, entity?: Entity, parent?: Channel | Room) => void
  onAction: (kind: Kind, entity: Entity, operation: string) => void
  tagName: (id: number) => string
}
const triggerLabels: Record<string, string> = { item_tags_changed: '标签实际变化', items_imported_created: '新图片入库', items_imported_reused: '复用已有图片', items_imported_restored: '入库恢复图片', thumbnail_generated: '缩略图生成完成' }
const tone = (state: string) => ['ready', 'verified', 'sent'].includes(state) ? 'good' : ['error', 'blocked'].includes(state) ? 'bad' : state === 'topic_unverified' ? 'warning' : 'neutral'

function useChildren<T>(path: string, enabled: boolean, revision: number, onNavigate: (path: string) => void) {
  const [items, setItems] = useState<T[]>([])
  const [page, setPage] = useState(1)
  const [total, setTotal] = useState(0)
  const [loading, setLoading] = useState(false)
  const [failed, setFailed] = useState(false)
  const sequence = useRef(0)
  const load = useCallback(async (next: number) => {
    const ticket = ++sequence.current
    setLoading(true); setFailed(false)
    const data = await request<Page<T>>(`${path}&page=${next}&page_size=20`, { onUnauthorized: () => onNavigate('/login') })
    if (ticket !== sequence.current) return
    if (data) { setItems(old => next === 1 ? data.items : [...old, ...data.items]); setPage(next); setTotal(data.total) }
    else setFailed(true)
    setLoading(false)
  }, [path, onNavigate])
  useEffect(() => {
    if (enabled) void load(1)
    return () => { sequence.current++ }
  }, [enabled, revision, load])
  return { items, total, loading, failed, retry: () => void load(1), more: () => void load(page + 1) }
}

function useBranch(open: boolean) {
  const [present, setPresent] = useState(open)
  useLayoutEffect(() => {
    if (open) { setPresent(true); return }
    const timer = window.setTimeout(() => setPresent(false), 240)
    return () => window.clearTimeout(timer)
  }, [open])
  return open || present
}
function Branch({ open, children }: { open: boolean; children: ReactNode }) {
  const inner = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => { if (inner.current) inner.current.inert = !open }, [open])
  return <div className={`channels__hierarchy-branch ${open ? 'is-open' : ''}`} aria-hidden={!open}>
    <div className="channels__hierarchy-branch-inner" ref={inner}>{children}</div>
  </div>
}

function SubscriptionList({ room, props }: { room: Room; props: Props }) {
  const items = useChildren<Subscription>(`/api/channel/subscriptions?room_id=${room.id}`, true, props.revision, props.onNavigate)
  return <div className="channels__hierarchy-children">
    <div className="channels__hierarchy-heading"><strong>推送订阅</strong><Button variant="neutral" onClick={() => props.onOpen('subscriptions', undefined, room)}>新增订阅</Button></div>
    {items.failed ? <div className="channels__hierarchy-empty">加载失败 <Button variant="neutral" onClick={items.retry}>重试</Button></div> : null}
    {items.loading && items.items.length === 0 && <p className="channels__hierarchy-empty">加载中…</p>}
    {!items.loading && !items.failed && items.total === 0 ? <EmptyState compact kind="collection" message="还没有推送订阅" /> : null}
    <div className="channels__hierarchy-grid">{items.items.map(subscription => {
      const condition = normalizeCondition(subscription.condition)
      return <article className={`channels__card channels__card--${subscription.invalid_reason ? 'bad' : subscription.enabled ? 'good' : 'neutral'}`} key={subscription.id}>
        <div className="channels__title"><strong>{subscription.name}</strong><div className="channels__badges"><span className={`channels__badge channels__badge--${subscription.enabled ? 'good' : 'neutral'}`}>{subscription.enabled ? '已启用' : '已暂停'}</span>{subscription.invalid_reason && <span className="channels__badge channels__badge--bad">配置异常</span>}</div></div>
        <p>{subscription.media_mode === 'original' || subscription.triggers.includes('items_imported_created') ? '原图文件' : '缩略图'}</p>
        <p>{condition.steps.length ? condition.steps.map(step => step.thumbnail_ready ? '缩略图已生成' : step.tag_ids.map(props.tagName).join(' 或 ')).join(' → ') : '全部活动图片'}</p>
        {subscription.invalid_reason && <p className="channels__error">{subscription.invalid_reason}</p>}
        <small>{subscription.triggers.map(trigger => triggerLabels[trigger] ?? trigger).join('、')}</small>
        <div className="channels__actions"><Button variant="neutral" onClick={() => props.onOpen('subscriptions', subscription, room)}>编辑与预览</Button><Button variant="danger" onClick={() => props.onAction('subscriptions', subscription, 'delete')}>删除</Button></div>
      </article>
    })}</div>
    {items.items.length < items.total && <Button variant="neutral" status={items.loading ? 'loading' : 'normal'} onClick={items.more}>加载更多订阅</Button>}
  </div>
}

function RoomItem({ room, channel, props }: { room: Room; channel: Channel; props: Props }) {
  const [open, setOpen] = useState(false)
  const present = useBranch(open)
  return <div className={`channels__hierarchy-node ${present ? 'channels__hierarchy-node--expanded' : ''}`}>
    <article className={`channels__card channels__card--${room.enabled ? tone(room.state.health) : 'neutral'}`}>
      <div className="channels__title"><strong>{room.name}</strong><div className="channels__badges"><span className={`channels__badge channels__badge--${room.enabled ? 'good' : 'neutral'}`}>{room.enabled ? '已启用' : '已停用'}</span><span className={`channels__badge channels__badge--${tone(room.state.health)}`}>{statusLabel[room.state.health] ?? (room.state.verified ? '地址已验证' : '地址待验证')}</span></div></div>
      <p>{room.kind} · <code>{room.external_id}{room.sub_id ? ` / ${room.sub_id}` : ''}</code></p>
      {room.state.error && <p className="channels__error">{errorLabel[room.state.error] ?? room.state.error}</p>}
      <div className="channels__actions"><Button variant="neutral" onClick={() => props.onOpen('rooms', room, channel)}>编辑</Button><Button variant="neutral" disabled={props.busy} onClick={() => props.onAction('rooms', room, 'verify')}>验证地址</Button><Button variant="neutral" onClick={() => props.onAction('rooms', room, 'test')}>测试发送</Button><Button variant="success" onClick={() => setOpen(!open)} aria-expanded={open}>{open ? '收起订阅' : '展开订阅'}<span className={`channels__branch-chevron ${open ? 'is-open' : ''}`} aria-hidden="true">⌄</span></Button><Button variant="danger" onClick={() => props.onAction('rooms', room, 'delete')}>删除</Button></div>
    </article>
    <Branch open={open}>{present && <SubscriptionList room={room} props={props}/>}</Branch>
  </div>
}
function ChannelItem({ channel, props }: { channel: Channel; props: Props }) {
  const [open, setOpen] = useState(false)
  const present = useBranch(open)
  const rooms = useChildren<Room>(`/api/channel/rooms?channel_id=${channel.id}`, open, props.revision, props.onNavigate)
  return <div className={`channels__hierarchy-node ${present ? 'channels__hierarchy-node--expanded' : ''}`}>
    <article className={`channels__card channels__card--${channel.enabled ? tone(channel.state.health) : 'neutral'}`}>
      <div className="channels__title"><strong>{channel.name}</strong><div className="channels__badges"><span className={`channels__badge channels__badge--${channel.enabled ? 'good' : 'neutral'}`}>{channel.enabled ? '已启用' : '已停用'}</span><span className={`channels__badge channels__badge--${tone(channel.state.health)}`}>{statusLabel[channel.state.health] ?? '待检查'}</span></div></div>
      <p>Telegram · @{channel.state.username || channel.external_bot_id} · 管理员 {channel.config.admin_user_ids.length} 位</p>
      {channel.state.error && <p className="channels__error">{errorLabel[channel.state.error] ?? channel.state.error}</p>}
      {!channel.config.admin_user_ids.length && <small>尚未授权管理员，/id 和 /help 均不回复。可在执行记录查看可信发送者 ID。</small>}
      <div className="channels__actions"><Button variant="neutral" onClick={() => props.onOpen('connections', channel)}>编辑</Button><Button variant="neutral" disabled={props.busy} onClick={() => props.onAction('connections', channel, 'check')}>检查连接</Button>{channel.state.error === 'webhook_conflict' && <Button variant="neutral" onClick={() => props.onAction('connections', channel, 'takeover')}>接管接收</Button>}<Button variant="success" onClick={() => setOpen(!open)} aria-expanded={open}>{open ? '收起频道' : '展开频道'}<span className={`channels__branch-chevron ${open ? 'is-open' : ''}`} aria-hidden="true">⌄</span></Button><Button variant="danger" onClick={() => props.onAction('connections', channel, 'delete')}>删除</Button></div>
    </article>
    <Branch open={open}>{present && <div className="channels__hierarchy-children">
      <div className="channels__hierarchy-heading"><strong>频道</strong><Button variant="neutral" onClick={() => props.onOpen('rooms', undefined, channel)}>新增频道</Button></div>
      {rooms.failed ? <div className="channels__hierarchy-empty">加载失败 <Button variant="neutral" onClick={rooms.retry}>重试</Button></div> : null}
      {rooms.loading && rooms.items.length === 0 && <p className="channels__hierarchy-empty">加载中…</p>}
      {!rooms.loading && !rooms.failed && rooms.total === 0 ? <EmptyState compact kind="channels" message="还没有频道" /> : null}
      <div className="channels__hierarchy-grid">{rooms.items.map(room => <RoomItem key={room.id} room={room} channel={channel} props={props}/>)}</div>
      {rooms.items.length < rooms.total && <Button variant="neutral" status={rooms.loading ? 'loading' : 'normal'} onClick={rooms.more}>加载更多频道</Button>}
    </div>}</Branch>
  </div>
}
export default function ChannelHierarchy(props: Props) {
  if (!props.loading && !props.channels.length) return <EmptyState kind="channels" message="还没有连接渠道" action={<Button onClick={() => props.onOpen('connections')}>新增渠道</Button>} />
  return <div className="channels__hierarchy-grid">{props.channels.map(channel => <ChannelItem key={channel.id} channel={channel} props={props}/>)}</div>
}
