import { useState } from 'react'
import Button from '../../../component/button'
import Dialog from '../../../component/dialog'
import InputField from '../../../component/input-field'
import request from '../../../utils/request'
import toast from '../../../utils/toast'
import type { TaskInfo } from '../types'

export function FileIndexScanAction({ onCreated }: { onCreated: () => void }) {
  const [open, setOpen] = useState(false)
  const [startDate, setStartDate] = useState('')
  const [endDate, setEndDate] = useState('')
  const [submitting, setSubmitting] = useState(false)
  const close = () => { if (!submitting) setOpen(false) }
  const run = async () => {
    setSubmitting(true)
    try {
      const created = await request<{ job_id: string }>('/api/file-index/scan', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ start_date: startDate, end_date: endDate })
      })
      if (!created) return
      setOpen(false)
      toast('已创建文件索引扫描任务，可在一次性任务中查看结果。', { type: 'success' })
      onCreated()
    } finally {
      setSubmitting(false)
    }
  }
  const reversed = Boolean(startDate && endDate && startDate > endDate)

  return (
    <>
      <article className="home__settings-action-card">
        <div className="home__settings-action-mark" aria-hidden="true">FI</div>
        <div className="home__settings-action-copy">
          <h4>文件索引扫描</h4>
          <p>按日期检查原文件与数据库记录是否对应。</p>
        </div>
        <Button variant="neutral" onClick={() => setOpen(true)}>扫描文件索引</Button>
      </article>
      <Dialog
        open={open}
        title="文件索引扫描"
        onClose={close}
        closeOnOverlay={!submitting}
        closeOnEsc={!submitting}
        actions={[
          { key: 'cancel', label: '关闭', variant: 'neutral', status: submitting ? 'disabled' : 'normal', onClick: close },
          { key: 'scan', label: '开始扫描', variant: 'primary', status: submitting ? 'loading' : !startDate || !endDate || reversed ? 'disabled' : 'normal', onClick: () => void run() }
        ]}
      >
        <div className="home__settings-form home__settings-form--double">
          <InputField
            type="date" leftText="起始日期" value={startDate}
            onChange={event => setStartDate(event.target.value)} status={submitting ? 'disabled' : 'normal'}
          />
          <InputField
            type="date" leftText="结束日期" value={endDate}
            onChange={event => setEndDate(event.target.value)} status={submitting ? 'disabled' : 'normal'}
          />
        </div>
        {reversed ? <p className="home__error">起始日期不能晚于结束日期。</p> : null}
        <p className="home__settings-note">按原文件的存储日期扫描，含起止日，最多 366 天。只报告差异，不改动文件。</p>
      </Dialog>
    </>
  )
}

type FileIndexReport = {
  files_checked: number
  indexed_paths_checked: number
  unreferenced_count: number
  missing_count: number
  unreferenced_samples: string[]
  missing_samples: string[]
}

export function FileIndexScanDetail({ task }: { task: TaskInfo }) {
  const report = (task.result ?? task.checkpoint?.report) as FileIndexReport | undefined
  const startDate = String(task.params?.start_date ?? '—')
  const endDate = String(task.params?.end_date ?? '—')

  return (
    <section className="home__task-detail-block">
      <div className="home__task-kv-row"><span>存储日期范围</span><strong>{startDate} 至 {endDate}</strong></div>
      {report ? (
        <>
          {task.status !== 'succeeded' ? <p className="home__settings-note">以下是已完成日期的扫描结果。</p> : null}
          <div className="home__task-stat-grid home__task-stat-grid--file-index">
            <div className="home__task-stat"><span>已检查原文件</span><strong>{report.files_checked}</strong></div>
            <div className="home__task-stat"><span>已检查索引路径</span><strong>{report.indexed_paths_checked}</strong></div>
            <div className="home__task-stat is-warning"><span>无记录的文件</span><strong>{report.unreferenced_count}</strong></div>
            <div className="home__task-stat is-warning"><span>缺失原文件</span><strong>{report.missing_count}</strong></div>
          </div>
          {report.unreferenced_count === 0 && report.missing_count === 0 && task.status === 'succeeded'
            ? <p className="home__settings-note">未发现文件与索引不一致。</p>
            : null}
          <FileIndexSamples title="无记录的文件" count={report.unreferenced_count} paths={report.unreferenced_samples} />
          <FileIndexSamples title="缺失原文件" count={report.missing_count} paths={report.missing_samples} />
        </>
      ) : <p className="home__settings-note">暂无扫描结果。</p>}
    </section>
  )
}

function FileIndexSamples({ title, count, paths }: { title: string; count: number; paths: string[] }) {
  if (!paths.length) return null
  return (
    <div className="home__task-subsection">
      <h4 className="home__task-subtitle">{title}{count > paths.length ? `（显示 ${paths.length} / ${count} 条）` : ''}</h4>
      <div className="home__task-error-list">
        {paths.map((path, index) => <div key={index} className="home__task-error-item">{path}</div>)}
      </div>
    </div>
  )
}
