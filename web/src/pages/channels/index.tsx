import EmptyState from '../../component/empty-state'
import { useState } from 'react'
import Button from '../../component/button'
import { useContextMenu } from '../../component/context-menu'
import Radio from '../../component/radio'
import Switch from '../../component/switch'
import InputField from '../../component/input-field'
import SelectField from '../../component/select-field'
import Dialog from '../../component/dialog'
import type { SelectFieldOption } from '../../component/select-field'
import type { TagTreeNode } from '../home/types'
import { toTagOptions } from '../home/utils'
import PageHeaderActions from '../home/sections/PageHeaderActions'
import { useChannels } from './useChannels'
import ChannelHierarchy from './ChannelHierarchy'
import { viewLabels, statusLabel, errorLabel, splitAdminIds, singleSelection } from './types'
import type { Channel, Execution, View } from './types'
import './style.css'
const time=(v?:number|null)=>v?new Date(v).toLocaleString():'—'
const triggers=[{key:'item_tags_changed',label:'标签实际变化'},{key:'items_imported_created',label:'新图片入库'},{key:'items_imported_reused',label:'复用已有图片'},{key:'items_imported_restored',label:'入库恢复图片'},{key:'thumbnail_generated',label:'缩略图生成完成'}]
const actionNames:Record<string,string>={retry:'重试',cancel:'取消',resolve_sent:'确认当前步骤已送达',resolve_retry:'接受重复风险并重试'}
const statusTone = (state: string) => ['ready', 'verified', 'sent', 'succeeded'].includes(state) ? 'good' : ['error', 'blocked', 'failed', 'unknown'].includes(state) ? 'bad' : ['processing', 'retrying', 'waiting', 'topic_unverified'].includes(state) ? 'warning' : 'neutral'
const eventKindLabels:Record<string,string>={channel_send_requested:'消息发送',channel_command_received:'Bot 命令',channel_platform_notice_received:'平台通知'}

function AdminIdsField({ value, onChange }: { value: string; onChange: (value: string) => void }) {
 const [ids, setIds] = useState(() => splitAdminIds(value))
 const [input, setInput] = useState('')
 const update = (nextIds: string[], nextInput: string) => {
  setIds(nextIds)
  setInput(nextInput)
  onChange([...nextIds, nextInput].filter(Boolean).join('\n'))
 }
 const commit = () => update(splitAdminIds([...ids, input].join('\n')), '')
 return <div className="channels__admin-field">
  <label htmlFor="channel-admin-id">Telegram 用户 ID</label>
  <div className="channels__admin-entries">
   {ids.map(id=><span className="channels__admin-chip" key={id}><span>{id}</span><button type="button" aria-label={`移除管理员 ${id}`} onMouseDown={event=>event.preventDefault()} onClick={()=>update(ids.filter(item=>item!==id),input)}>×</button></span>)}
   <input id="channel-admin-id" inputMode="numeric" autoComplete="off" value={input} placeholder={ids.length?'添加其他 ID':'输入数字用户 ID'} onChange={event=>{const value=event.target.value;if (/[\s,，]/.test(value)) update(splitAdminIds([...ids,value].join('\n')), '');else update(ids,value)}} onBlur={commit} onKeyDown={event=>{if(event.key==='Enter'){event.preventDefault();commit()}}}/>
  </div>
  <small>输入 ID 后按回车，也可以粘贴多个 ID。</small>
 </div>
}
export default function ChannelsSection({onNavigate,tagTree,view,onChangeView}:{onNavigate:(p:string)=>void;tagTree:TagTreeNode[];view:View;onChangeView:(view:View)=>void}){
 const m=useChannels(onNavigate,view,onChangeView)
 const [previewOpen,setPreviewOpen]=useState(false)
 const {openMenu}=useContextMenu()
 const channelOptions:SelectFieldOption[]=m.channels.map(c=>({key:String(c.id),label:`${c.name} · @${c.state.username||c.external_bot_id}`}))
 const roomOptions:SelectFieldOption[]=m.rooms.filter(r=>m.view!=='events'||!m.channelFilter||r.channel_id===Number(m.channelFilter)).map(r=>({key:String(r.id),label:`${r.name} · #${r.id} · ${r.external_id}${r.sub_id?` / ${r.sub_id}`:''}`}))
 const channelName=(id:number)=>m.channels.find(c=>c.id===id)?.name??`渠道 #${id}`
 const roomName=(id:number)=>m.rooms.find(c=>c.id===id)?.name??`频道 #${id}`
 const tags=toTagOptions(tagTree)
 const tagName=(id:number):string=>{const find=(items:SelectFieldOption[]):string|undefined=>{for(const item of items){if(item.key===String(id))return item.label;const child=item.children&&find(item.children);if(child)return child}return undefined};return find(tags)??`#${id}`}
 const draft=m.draft

 return <div className="channels">
  <PageHeaderActions>{m.view==='events'&&<div className="channels__filters"><SelectField fitOptions mode="single" placeholder="全部渠道" options={[{key:'',label:'全部渠道'},...channelOptions]} value={m.channelFilter} onChange={v=>m.setChannelFilter(singleSelection(v))}/>{['subscriptions','events'].includes(m.view)&&<SelectField fitOptions mode="single" placeholder="全部频道" options={[{key:'',label:'全部频道'},...roomOptions]} value={m.roomFilter} onChange={v=>m.setRoomFilter(singleSelection(v))}/>} {m.view==='events'&&<SelectField fitOptions mode="single" placeholder="全部状态" options={[{key:'',label:'全部状态'},...['pending','processing','retrying','waiting','succeeded','skipped','failed'].map(key=>({key,label:statusLabel[key]}))]} value={m.statusFilter} onChange={v=>m.setStatusFilter(singleSelection(v))}/>} {m.moreOptions&&<Button variant="neutral" onClick={m.loadMoreOptions}>加载更多筛选选项</Button>}</div>}{m.view==='events'&&<span className="channels__queue-count">待发送或重试 {m.result.queued_sends??0}</span>}{m.view==='events'&&<Button variant="neutral" title="清理当前筛选范围内所有页的成功或已跳过记录；保留发送证据及其他状态" disabled={m.busy||m.loading} onClick={m.clearCompleted}>清理已完成</Button>}<Button variant="neutral" status={m.loading?'loading':'normal'} onClick={m.refresh}>刷新</Button>{m.view!=='events'&&<Button onClick={()=>m.open('connections')}>新增渠道</Button>}</PageHeaderActions>
  <div className="channels__workspace">
   {m.view !== 'events' ? <ChannelHierarchy channels={m.result.items as Channel[]} loading={m.loading} busy={m.busy} revision={m.revision} onNavigate={onNavigate} onOpen={m.open} onAction={m.action} tagName={tagName}/> : <>
   {m.result.items.length===0&&!m.loading&&<EmptyState kind={m.channelFilter||m.roomFilter||m.statusFilter?'search':'history'} message={m.channelFilter||m.roomFilter||m.statusFilter?'没有符合筛选条件的执行记录':'暂无执行记录'} />}
  <div className="channels__list">
  {m.result.items.map(row=>{
   const e=row as Execution;const unknown=e.error==='unknown'||e.display_status==='unknown';const state=unknown?'unknown':e.display_status??e.status;return <article className={`channels__event channels__card--${statusTone(state)}`} key={e.id}><div className={`channels__event-state channels__event-state--${state}`}><span aria-hidden="true"/><strong>{unknown?'可能已送达':e.error==='send_pacing'?'排队中':e.error==='rate_limited'?'平台限流':statusLabel[state]??e.status}</strong></div><div className="channels__event-content"><div className="channels__event-primary"><strong>{eventKindLabels[e.kind]??e.kind}</strong><span>{channelName(e.target.channel_id)}{e.target.room_id?` → ${roomName(e.target.room_id)}`:''}{e.target.item_id?` · 图片 #${e.target.item_id}`:''}{e.target.subscription_id?` · 订阅 #${e.target.subscription_id}`:''}</span></div><div className="channels__event-meta">{e.target.sender_user_id&&<span>发送者：{e.target.sender_name?`${e.target.sender_name} · `:''}{e.target.sender_user_id}</span>}{e.error&&<span className={e.error==='send_pacing'?'':'channels__error'}>{errorLabel[e.error]??e.error}</span>}{e.archived&&<span>详情已归档</span>}{e.retry_count>0&&<span>重试 {e.retry_count} 次</span>}{e.next_attempt_at&&<span>下次尝试 {time(e.next_attempt_at)}</span>}</div></div><time className="channels__event-time">{time(e.created_at)}</time><div className="channels__event-actions"><Button variant="neutral" onClick={()=>m.setDetail(e)}>详情</Button>{e.allowed_operations.map(a=><Button variant={a==='resolve_retry'?'danger':'neutral'} key={a} onClick={()=>m.eventAction(e,a)}>{actionNames[a]??a}</Button>)}</div></article>
  })}</div></>}
  {(m.result.total > 0 || m.page > 1) && <div className="channels__pagination"><span>共 {m.result.total} 条 · 第 {m.page} 页</span><Button variant="neutral" disabled={m.page<=1||m.loading} onClick={()=>m.setPage(m.page-1)}>上一页</Button><Button variant="neutral" disabled={m.page*20>=m.result.total||m.loading} onClick={()=>m.setPage(m.page+1)}>下一页</Button></div>}
  </div>
  <Dialog open={!!draft} title={`${draft?.id?'编辑':'新增'}${viewLabels[m.formView]}`} size="lg" onClose={m.close} actions={[{key:'cancel',label:'取消',variant:'neutral',status:m.busy?'disabled':'normal',onClick:m.close},{key:'save',label:'保存',status:m.busy?'loading':'normal',onClick:m.save}]}>
   {draft&&<fieldset disabled={m.busy} className={`channels__form ${m.formView==='subscriptions'?'channels__form--flow':''}`}>
    <div className="channels__form-intro"><Switch checked={draft.enabled} onChange={enabled=>m.patch({enabled})} label="启用"/></div>
    <section className="channels__form-section"><div className="channels__section-body"><label className="channels__field"><span>名称</span><InputField ariaLabel="名称" placeholder={m.formView==='connections'?'例如：图片推送 Bot':m.formView==='rooms'?'例如：私人频道':'例如：精选图片'} value={draft.name} onChange={e=>m.patch({name:e.target.value})}/></label>
    {m.formView==='connections'&&<label className="channels__field"><span>Bot Token</span><InputField type="password" ariaLabel="Bot Token" value={draft.token} autoComplete="new-password" placeholder={draft.id?'留空保留已配置 Token':'填写 Telegram Bot Token'} onChange={e=>m.patch({token:e.target.value})}/><small>Token 加密保存，保存后不会显示。</small></label>}
    {m.formView==='rooms'&&<><div className="channels__field-grid"><label className="channels__field"><span>所属渠道</span><SelectField mode="single" placeholder="选择渠道" options={channelOptions} disabled={!!draft.id} value={draft.channel_id} onChange={v=>m.patch({channel_id:singleSelection(v)})}/></label><label className="channels__field"><span>目标类型</span><SelectField mode="single" disabled={!!draft.id} options={[{key:'private',label:'用户私聊'},{key:'group',label:'群组'},{key:'channel',label:'Telegram Channel'},{key:'topic',label:'群话题'}]} value={singleSelection(draft.kind)} onChange={v=>m.patch({kind:singleSelection(v),sub_id:''})}/></label></div><label className="channels__field"><span>Chat ID</span><InputField ariaLabel="频道 ID" readOnly={!!draft.id} value={draft.external_id} placeholder="数字 ID 或 @公开用户名" onChange={e=>m.patch({external_id:e.target.value})}/></label>{singleSelection(draft.kind)==='topic'&&<label className="channels__field"><span>话题 ID</span><InputField ariaLabel="话题 ID" readOnly={!!draft.id} value={draft.sub_id} onChange={e=>m.patch({sub_id:e.target.value})}/></label>}<p className="channels__note">频道地址保存后不可直接替换。话题需收到管理员命令，或测试发送成功后才能验证。</p></>}
    {m.formView==='subscriptions'&&<label className="channels__field"><span>目标频道</span><SelectField mode="single" disabled={!draft.id} placeholder="选择目标频道" options={roomOptions} value={draft.room_id} onChange={v=>m.patch({room_id:singleSelection(v)})}/></label>}
    </div></section>
    {m.formView==='connections'&&<section className="channels__form-section channels__admin-section"><h3 className="channels__form-heading">管理员权限</h3><div className="channels__admin-content"><AdminIdsField value={draft.admins} onChange={admins=>m.patch({admins})}/><div className="channels__admin-help"><strong>如何获取用户 ID？</strong><p>先向 Bot 发送命令，再到执行记录查看发送者 ID。</p><p>仅名单内用户可以使用 <code>/id</code> 和 <code>/help</code>。群管理员不会自动授权。</p></div></div></section>}
    {m.formView==='subscriptions'&&<div className="channels__chain">
     <div className="channels__chain-block channels__chain-trigger"><div className="channels__chain-bar"><strong>当图片发生变化时</strong><span>触发</span></div><div className="channels__chain-body"><SelectField mode="multiple" options={triggers} value={draft.triggers} onChange={v=>{const triggers=v as string[];m.patch({triggers,...(triggers.includes('items_imported_created')?{media_mode:'original'}:{})})}}/></div></div>
     {draft.condition.steps.map((step,index)=><div className="channels__chain-link channels__chain-filter" key={index}><span className="channels__chain-connector" aria-hidden="true"/><span className="channels__chain-operator">{index===0?'然后':'并且'}</span><div className="channels__chain-block"><div className="channels__chain-bar"><strong>{step.thumbnail_ready?'缩略图已生成':'筛选标签'}</strong><button type="button" aria-label={`删除第 ${index+1} 个筛选条件`} onClick={()=>m.patch({condition:{...draft.condition,steps:draft.condition.steps.filter((_,i)=>i!==index)}})}>×</button></div>{!step.thumbnail_ready&&<div className="channels__chain-body channels__chain-filter-body"><p>包含任一标签</p><SelectField mode="multiple" options={tags} value={step.tag_ids.map(String)} onChange={v=>m.patch({condition:{...draft.condition,steps:draft.condition.steps.map((item,i)=>i===index?{...item,tag_ids:(v as string[]).map(Number)}:item)}})} placeholder="选择标签" searchPlaceholder="搜索名称或别名"/><Switch label="包含下级标签" checked={step.include_descendants} onChange={include_descendants=>m.patch({condition:{...draft.condition,steps:draft.condition.steps.map((item,i)=>i===index?{...item,include_descendants}:item)}})}/></div>}</div></div>)}
     <div className="channels__chain-add"><span className="channels__chain-connector" aria-hidden="true"/><Button variant="neutral" aria-haspopup="menu" onClick={event=>openMenu(event,{anchorToTarget:true,items:[{key:'tags',label:'标签筛选',onClick:()=>m.patch({condition:{...draft.condition,steps:[...draft.condition.steps,{tag_ids:[],include_descendants:false}]}})},{key:'thumbnail',label:'缩略图已生成',onClick:()=>m.patch({condition:{...draft.condition,steps:[...draft.condition.steps,{tag_ids:[],include_descendants:false,thumbnail_ready:true}]}})}]})}>＋ 添加筛选条件</Button></div>
     <div className="channels__chain-link"><span className="channels__chain-connector" aria-hidden="true"/><div className="channels__chain-block channels__chain-send"><div className="channels__chain-bar"><strong>发送到频道</strong><span>动作</span></div><div className="channels__chain-body"><div className="channels__field"><span>图片发送方式</span><Radio ariaLabel="图片发送方式" options={draft.triggers.includes('items_imported_created')?[{key:'original',label:'原图文件'}]:[{key:'preview',label:'缩略图'},{key:'original',label:'原图文件'}]} value={draft.media_mode} onChange={media_mode=>m.patch({media_mode})}/></div><label className="channels__field"><span>消息模板（纯文本）</span><textarea rows={3} value={draft.template} onChange={e=>m.patch({template:e.target.value})}/><small>可用变量：{'{{name}} {{item_id}} {{tags}} {{source_urls}} {{created_at}} {{detail_url}}'}</small></label></div></div></div>
     <div className="channels__chain-test"><Button variant="neutral" onClick={()=>setPreviewOpen(true)}>测试规则</Button><small>只读预览，不会发送消息</small></div>
    </div>}

    {m.moreOptions&&<Button variant="neutral" onClick={m.loadMoreOptions}>加载更多 Bot / 频道选项</Button>}</fieldset>}
   <Dialog open={!!draft&&previewOpen} title="测试规则" description="输入图库图片 ID，检查筛选结果和消息内容。测试不会发送消息。" size="md" onClose={()=>setPreviewOpen(false)} actions={[{key:'close',label:'关闭',variant:'neutral',onClick:()=>setPreviewOpen(false)}]}>
    <div className="channels__test-tool"><label className="channels__field"><span>图片 ID</span><small>差分组请填写首图 ID</small></label><div className="channels__preview-controls"><InputField type="number" placeholder="输入图片 ID" ariaLabel="预览图片 ID" value={m.previewId} onChange={e=>m.setPreviewId(e.target.value)}/><Button variant="neutral" disabled={m.busy||!m.previewId} onClick={m.runPreview}>只读预览</Button></div>{m.preview&&<div className="channels__preview"><strong>{m.preview.matches?'当前条件匹配':'当前条件不匹配'} · {m.preview.item_ids.length} 张图片 · {m.preview.steps} 个消息步骤{m.preview.duplicate?' · 已有发送意图，将防止重复':''}</strong><pre>{m.preview.text}</pre><small>预览不会创建发送事件或实际外发。</small></div>}</div>
   </Dialog>
  </Dialog>
  <Dialog open={!!m.confirmation} title={m.confirmation?.title??''} description={m.confirmation?.description} onClose={()=>{if(!m.busy)m.setConfirmation(null)}} actions={[{key:'cancel',label:'取消',variant:'neutral',status:m.busy?'disabled':'normal',onClick:()=>m.setConfirmation(null)},{key:'confirm',label:'确认',variant:'danger',status:m.busy?'loading':'normal',onClick:()=>void m.confirmation?.run()}]}/>
  <Dialog open={!!m.detail} title="事件执行详情" size="lg" onClose={()=>m.setDetail(null)}>{m.detail&&<div className="channels__detail"><code>{m.detail.id}</code><p>{statusLabel[m.detail.display_status??m.detail.status]??m.detail.status} · {time(m.detail.created_at)}</p>{m.detail.target.chat_id&&<p>Chat ID：<code>{m.detail.target.chat_id}</code></p>}{m.detail.target.thread_id&&<p>话题 ID：<code>{m.detail.target.thread_id}</code></p>}{m.detail.target.sender_user_id&&<p>发送者 ID：<code>{m.detail.target.sender_user_id}</code></p>}{m.detail.target.text&&<pre>{m.detail.target.text}</pre>}{m.detail.consumers.map(c=><section key={c.key}><strong>{c.key} · {c.attempt_count} 次执行</strong>{c.last_error_code&&<p>{errorLabel[c.last_error_code]??c.last_error_code}</p>}{c.progress?.parts?.map((part,i)=><p key={i}>步骤 {i+1}：{statusLabel[part.state]??part.state}{part.message_id?` · 消息ID ${part.message_id}`:''}</p>)}<pre>{JSON.stringify(c.result,null,2)}</pre></section>)}</div>}</Dialog>
 </div>
}
