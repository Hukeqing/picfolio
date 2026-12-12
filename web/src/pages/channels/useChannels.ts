import { useCallback, useEffect, useRef, useState } from 'react'
import request from '../../utils/request'
import toast from '../../utils/toast'
import { blankDraft, subscriptionBody, splitAdminIds, singleSelection, normalizeCondition } from './types'
import type { Channel, Room, Subscription, Page, Execution, View, Entity, Draft } from './types'
export function useChannels(onNavigate: (path: string) => void, view: View, onChangeView: (view: View) => void) {
  const [page, setPage] = useState(1)
  const [channelFilter, setChannelFilter] = useState('')
  const [roomFilter, setRoomFilter] = useState('')
  const [statusFilter, setStatusFilter] = useState('')
  const [loaded, setLoaded] = useState<{ view: View; data: Page<Entity | Execution> } | null>(null)
  const result: Page<Entity | Execution> = loaded?.view === view ? loaded.data : { items: [], total: 0, page, page_size: 20 }
  const [channels, setChannels] = useState<Channel[]>([])
  const [rooms, setRooms] = useState<Room[]>([])
  const [optionPage, setOptionPage] = useState(1)
  const [moreRooms, setMoreRooms] = useState(false)
  const [moreChannels, setMoreChannels] = useState(false)
  const [loading, setLoading] = useState(false)
  const [busy, setBusy] = useState(false)
  const lock = useRef(false)
  const sequence = useRef(0)
  const formSequence = useRef(0)
  const [draft, setDraft] = useState<Draft | null>(null)
  const [formView, setFormView] = useState<Exclude<View, 'events'>>('connections')
  const [revision, setRevision] = useState(0)
  const [previewId, setPreviewId] = useState('')
  const [preview, setPreview] = useState<{matches:boolean;text:string;steps:number;item_ids:number[];duplicate?:boolean}|null>(null)
  const [detail, setDetail] = useState<Execution | null>(null)
  const [confirmation, setConfirmation] = useState<{title:string;description:string;run:()=>Promise<void>}|null>(null)
  const unauthorized = useCallback(() => onNavigate('/login'), [onNavigate])
  const changeView = (next: View) => { if (!lock.current) onChangeView(next) }
  useEffect(() => { setDraft(null); setPage(1); setDetail(null) }, [view])
  const loadOptions = useCallback(async (nextPage=1) => {
    const [c,r] = await Promise.all([request<Page<Channel>>(`/api/channel/connections?page=${nextPage}&page_size=100`,{onUnauthorized:unauthorized}),request<Page<Room>>(`/api/channel/rooms?page=${nextPage}&page_size=100`,{onUnauthorized:unauthorized})])
    if(c){setChannels(old=>nextPage===1?c.items:[...old,...c.items.filter(v=>!old.some(x=>x.id===v.id))]);setMoreChannels(c.page*c.page_size<c.total)}
    if(r){setRooms(old=>nextPage===1?r.items:[...old,...r.items.filter(v=>!old.some(x=>x.id===v.id))]);setMoreRooms(r.page*r.page_size<r.total)}
    setOptionPage(nextPage)
  },[unauthorized])
  const load = useCallback(async () => {
    const ticket=++sequence.current;setLoading(true)
    const q=new URLSearchParams({page:String(page),page_size:'20'})
    if(channelFilter)q.set('channel_id',channelFilter)
    if(roomFilter)q.set('room_id',roomFilter)
    if(statusFilter && view==='events')q.set('status',statusFilter)
    const data=await request<Page<Entity|Execution>>(`/api/channel/${view}?${q}`,{onUnauthorized:unauthorized})
    if(ticket===sequence.current){if(data)setLoaded({view,data});setLoading(false)}
  },[page,channelFilter,roomFilter,statusFilter,view,unauthorized])
  useEffect(()=>{void load();return()=>{sequence.current++}},[load])
  useEffect(()=>{void loadOptions()},[loadOptions])
  useEffect(()=>{if(view!=='events')return;const timer=window.setInterval(()=>void load(),5000);return()=>window.clearInterval(timer)},[load,view])
  const patch = (value: Partial<Draft>) => { formSequence.current++;setPreview(null);setDraft(d=>d?{...d,...value}:d) }
  const open = (kind: Exclude<View, 'events'>, entity?: Entity, parent?: Channel | Room) => {
    if(lock.current)return
    formSequence.current++;setPreview(null);setPreviewId('');setFormView(kind)
    const value=blankDraft();value.channel_id=channelFilter||String(channels[0]?.id??'');value.room_id=roomFilter||String(rooms[0]?.id??'')
    if(parent && 'external_bot_id' in parent){value.channel_id=String(parent.id);setChannels(old=>old.some(c=>c.id===parent.id)?old:[...old,parent])}
    if(parent && 'external_id' in parent){value.channel_id=String(parent.channel_id);value.room_id=String(parent.id);setRooms(old=>old.some(r=>r.id===parent.id)?old:[...old,parent])}
    if(entity){value.id=entity.id;value.version=entity.version;value.name=entity.name;value.enabled=entity.enabled
      if('external_bot_id' in entity)value.admins=entity.config.admin_user_ids.join('\n')
      if('external_id' in entity){value.channel_id=String(entity.channel_id);value.kind=entity.kind;value.external_id=entity.external_id;value.sub_id=entity.sub_id}
      if('condition' in entity){value.room_id=String(entity.room_id);value.triggers=entity.triggers;value.condition=normalizeCondition(entity.condition);value.template=entity.template;value.media_mode=entity.triggers.includes('items_imported_created')?'original':entity.media_mode}
    }
    setDraft(value)
  }
  const close = () => {if(!lock.current){formSequence.current++;setDraft(null);setPreview(null)}}
  const mutate = async (run:()=>Promise<void>) => {if(lock.current)return;lock.current=true;setBusy(true);try{await run()}finally{lock.current=false;setBusy(false)}}
  const save = () => void mutate(async()=>{
    if(!draft)return
    let body:unknown
    if(formView==='connections')body={name:draft.name,enabled:draft.enabled,token:draft.token||null,admin_user_ids:splitAdminIds(draft.admins),expected_version:draft.version??null}
    else if(formView==='rooms')body={name:draft.name,enabled:draft.enabled,channel_id:Number(draft.channel_id),kind:singleSelection(draft.kind),external_id:draft.external_id.trim(),sub_id:singleSelection(draft.kind)==='topic'?draft.sub_id.trim():'',expected_version:draft.version??null}
    else body=subscriptionBody(draft)
    const data=await request<Entity>(`/api/channel/${formView}${draft.id?`/${draft.id}`:''}`,{method:draft.id?'PUT':'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body),timeoutMs:20000,onUnauthorized:unauthorized,onError:(_,status)=>{if(status===409)toast('配置已变化，草稿已保留，请重新打开当前记录核对。',{type:'error'})}})
    if(data){setRevision(v=>v+1);setDraft(null);setPreview(null);toast('已保存',{type:'success'});await Promise.all([load(),loadOptions()])}
  })
  const action = (kind: Exclude<View, 'events'>, entity:Entity, operation:string) => {
    const label=operation==='test'?'测试发送':operation==='takeover'?'接管接收':operation==='delete'?'删除':'检查'
    const run=async()=>{await mutate(async()=>{
      const path=`/api/channel/${kind}/${entity.id}`
      const data=operation==='delete'
        ?await request(`${path}?expected_version=${entity.version}`,{method:'DELETE',expect:'none',onUnauthorized:unauthorized})
        :operation==='test'
          ?await request(`${path}/test`,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({request_id:crypto.randomUUID()}),expect:'none',onUnauthorized:unauthorized})
          :await request<Entity>(`${path}/${operation}`,{method:'POST',timeoutMs:30000,onUnauthorized:unauthorized})
      if(data){setRevision(v=>v+1);setConfirmation(null);await Promise.all([load(),loadOptions()]);toast(operation==='test'?'测试事件已创建，请查看执行记录。':'操作完成',{type:'success'})}
    })}
    if(['test','takeover','delete'].includes(operation))setConfirmation({title:`${label}：${entity.name}`,description:operation==='test'?'将向该频道实际发送一条固定测试消息。':operation==='takeover'?'将移除该 Bot 已有的 Webhook 并切换到 拾绘 Picfolio 长轮询，保留平台待处理更新。':'将停用并删除这条配置，尚未发送的事件会在执行时跳过；已发送消息不会撤回。',run})
    else void run()
  }
  const eventAction = (event:Execution, operation:string) => {
    const names:Record<string,string>={retry:'重试',cancel:'取消后续执行',resolve_sent:'确认当前步骤已送达',resolve_retry:'接受可能重复并重试'}
    setConfirmation({title:names[operation]??operation,description:operation==='resolve_retry'?'平台可能已接收消息，再次发送可能产生重复。':operation==='resolve_sent'?'将按人工判断确认当前结果未知的步骤已送达，平台并未提供确定送达证据。剩余步骤会继续发送；如需停止，请先取消后续执行。已取消的事件不会恢复发送。':'只操作本事件，保留已成功的步骤。',run:async()=>{await mutate(async()=>{const ok=await request(`/api/channel/events/${event.id}/${operation}`,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({expected_version:event.version,confirm:true}),expect:'none',onUnauthorized:unauthorized});if(ok){setConfirmation(null);setDetail(null);await load()}})}})
  }
  const clearCompleted = () => void mutate(async()=>{
    const q=new URLSearchParams()
    if(channelFilter)q.set('channel_id',channelFilter)
    if(roomFilter)q.set('room_id',roomFilter)
    if(statusFilter)q.set('status',statusFilter)
    const data=await request<{cleared:number}>(`/api/channel/events/clear?${q}`,{method:'POST',onUnauthorized:unauthorized})
    if(data){toast(`已清理 ${data.cleared} 条已完成记录`,{type:'success'});setDetail(null);if(page!==1)setPage(1);else await load()}
  })
  const runPreview = () => void mutate(async()=>{if(!draft||!previewId)return;const ticket=formSequence.current;const data=await request<{matches:boolean;text:string;steps:number;item_ids:number[];duplicate?:boolean}>('/api/channel/preview',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({subscription:subscriptionBody(draft),item_id:Number(previewId),subscription_id:draft.id??null}),onUnauthorized:unauthorized});if(ticket===formSequence.current)setPreview(data)})
  return {view,formView,revision,changeView,page,setPage,channelFilter,setChannelFilter:(v:string)=>{setPage(1);setRoomFilter('');setChannelFilter(v)},roomFilter,setRoomFilter:(v:string)=>{setPage(1);setRoomFilter(v)},statusFilter,setStatusFilter:(v:string)=>{setPage(1);setStatusFilter(v)},result,channels,rooms,clearCompleted,moreOptions:moreChannels||moreRooms,loadMoreOptions:()=>void loadOptions(optionPage+1),loading,busy,draft,patch,open,close,save,action,eventAction,previewId,setPreviewId:(value:string)=>{formSequence.current++;setPreview(null);setPreviewId(value)},preview,runPreview,detail,setDetail,confirmation,setConfirmation,refresh:()=>{setRevision(v=>v+1);void Promise.all([load(),loadOptions()])}}
}
