import { useState } from 'react'
import Button from '../../../component/button'
import InputField from '../../../component/input-field'
import request from '../../../utils/request'
import toast from '../../../utils/toast'
import type { TaskInfo } from '../types'

type Field = { key: string; label: string; min: number; max: number; crawler?: boolean; telegram?: boolean }
const common: Field[] = [
  { key: 'batch_size', label: '每批处理数量', min: 1, max: 100 },
  { key: 'max_batch_seconds', label: '每批时间预算（秒）', min: 1, max: 600 }
]
const crawlerFields: Field[] = [
  { key: 'interval_seconds', label: '收集间隔（秒）', min: 60, max: 604800, crawler: true },
  { key: 'discovery_accounts_per_run', label: '每轮最多检查账号', min: 1, max: 100, crawler: true },
  { key: 'discovery_pages_per_account', label: '每个账号最多检查页数', min: 2, max: 10, crawler: true },
  { key: 'discovery_budget_seconds', label: '发现阶段预算（秒）', min: 1, max: 300, crawler: true },
  { key: 'download_links_per_run', label: '每轮最多处理链接', min: 1, max: 100, crawler: true },
  { key: 'download_budget_seconds', label: '下载阶段预算（秒）', min: 1, max: 300, crawler: true },
  { key: 'network_failure_threshold', label: '网络失败保护阈值', min: 1, max: 10, crawler: true },
  { key: 'max_feed_pages', label: '动态最大扫描页数', min: 2, max: 100, crawler: true }
]

const telegramFields: Field[] = [
  { key: 'chat_interval_ms', label: '每条消息聊天间隔（毫秒）', min: 1000, max: 60000, telegram: true },
  { key: 'bot_interval_ms', label: 'Bot 消息间隔（毫秒）', min: 100, max: 60000, telegram: true },
  { key: 'max_chat_interval_ms', label: '限流后最大聊天间隔（毫秒）', min: 1000, max: 3600000, telegram: true },
  { key: 'retry_margin_ms', label: '限流等待余量（毫秒）', min: 0, max: 60000, telegram: true },
  { key: 'recovery_successes', label: '降速恢复所需连续成功次数', min: 1, max: 10000, telegram: true }
]

export default function JobExecutionConfig({ task, onSaved }: { task: TaskInfo; onSaved: (task: TaskInfo) => void }) {
  const fields = [...common.filter((field) => task.kind !== 'crawler' || field.key !== 'batch_size'), ...(task.kind === 'crawler' ? crawlerFields : []), ...(task.kind === 'dispatch_events' ? telegramFields : []), ...((task.kind === 'generate_missing_snapshots' || task.kind === 'similarity') ? [{ key: 'schedule_interval_seconds', label: '扫描间隔（秒）', min: 1, max: 604800 }] : [])]
  const [values, setValues] = useState<Record<string, string>>({})
  const [editing, setEditing] = useState(false)
  const [saving, setSaving] = useState(false)
  const config = task.execution_config ?? {}
  const crawler = (config.crawler ?? {}) as Record<string, unknown>
  const telegram = (config.telegram_pacing ?? {}) as Record<string, unknown>
  const currentValues = { ...config, ...crawler, ...telegram }

  const startEditing = () => {
    setValues(Object.fromEntries(Object.entries(currentValues).filter(([, value]) => typeof value === 'number').map(([key, value]) => [key, String(value)])))
    setEditing(true)
  }

  const save = async () => {
    for (const field of fields) {
      const value = Number(values[field.key])
      if (!values[field.key] || !Number.isInteger(value) || value < field.min || value > field.max) {
        toast(`${field.label}请输入 ${field.min} 至 ${field.max} 的整数`, { type: 'error' }); return
      }
    }
    if (task.kind === 'dispatch_events' && Number(values.max_chat_interval_ms) < Number(values.chat_interval_ms)) {
      toast('最大聊天间隔不能小于每条消息聊天间隔', { type: 'error' }); return
    }
    const payload: Record<string, unknown> = { batch_size: Number(values.batch_size ?? 10), max_batch_seconds: Number(values.max_batch_seconds) }
    if (task.kind === 'dispatch_events') payload.telegram_pacing = Object.fromEntries(telegramFields.map(({ key }) => [key, Number(values[key])]))
    if (task.kind === 'crawler') payload.crawler = Object.fromEntries(crawlerFields.map(({ key }) => [key, Number(values[key])]))
    if ((task.kind === 'generate_missing_snapshots' || task.kind === 'similarity')) payload.schedule_interval_seconds = Number(values.schedule_interval_seconds)
    setSaving(true)
    const result = await request<TaskInfo>(`/api/jobs/${encodeURIComponent(task.id!)}/config`, { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(payload) })
    setSaving(false)
    if (result) { onSaved(result); setEditing(false); toast('任务配置已保存，下次执行时生效。', { type: 'success' }) }
  }
  if (!task.id || !task.execution_config) return null
  return <section className="home__task-detail-block home__task-config">
    <div className="home__task-config-heading">
      <h3 className="home__task-detail-title">执行配置</h3>
      {!editing ? <Button variant="neutral" onClick={startEditing}>编辑</Button> : null}
    </div>

    <div className="home__task-detail-grid">{fields.map((field) => <div className="home__task-detail-item" key={field.key}>
      <span>{field.label}</span>
      {editing
        ? <InputField type="number" ariaLabel={field.label} value={values[field.key] ?? ''} disabled={saving} onChange={(event) => setValues({ ...values, [field.key]: event.target.value })} />
        : <strong>{typeof currentValues[field.key] === 'number' ? String(currentValues[field.key]) : '—'}</strong>}
    </div>)}</div>
    <p className="home__settings-note">当前任务下次执行时使用新配置。时间预算不会中断正在处理的单项。</p>
    {editing ? <div className="home__task-config-actions">
      <Button variant="neutral" disabled={saving} onClick={() => setEditing(false)}>取消</Button>
      <Button variant="primary" status={saving ? 'loading' : 'normal'} onClick={() => void save()}>保存配置</Button>
    </div> : null}
  </section>
}
