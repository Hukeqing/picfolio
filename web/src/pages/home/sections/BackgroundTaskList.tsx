import EmptyState from '../../../component/empty-state'
import { useState } from 'react'
import Dialog from '../../../component/dialog'
import { groupBackgroundTasks, summarizeBackgroundTasks } from '../backgroundTaskGroups'
import Button from '../../../component/button'
import type { TaskInfo } from '../types'
import { formatTaskKindLabel, formatTaskTimestamp, getBackgroundTaskSchedule, getBackgroundTaskState, getTaskKey } from '../utils'

type BackgroundTaskListProps = {
  detailOpen?: boolean
  tasks: TaskInfo[]
  taskActionLoading: Record<string, boolean>
  openTaskDetail: (task: TaskInfo) => Promise<void>
  handleTaskAction: (taskId: string, action: 'retry' | 'run-now' | 'pause' | 'resume') => Promise<void>
}

const descriptions: Record<string, string> = {
  dispatch_events: '处理到期事件，按当前状态执行，并重试临时失败。',
  similarity: '分批分析新图片，发现视觉重复和作品差分。',
  generate_missing_snapshots: '定期检查并补齐缺失的缩略图。',
  crawler: '串行发现已连接账号的关注动态，并分批下载到待确认区。'
}

function TaskCards({ tasks, taskActionLoading, openTaskDetail, handleTaskAction }: BackgroundTaskListProps) {
  return (
    <div className="home__background-task-list">
      {tasks.length === 0 ? <EmptyState compact kind="tasks" message="暂无后台周期任务" /> : tasks.map((task, index) => {
        const state = getBackgroundTaskState(task)
        const status = (task.status ?? '').toLowerCase()
        const busy = Boolean(taskActionLoading[getTaskKey(task, index)])
        return (
          <article key={getTaskKey(task, index)} className={`home__background-task home__background-task--${status}`}>
            <div className="home__background-task-copy">
              <div className="home__background-task-heading">
                <h4 className="home__task-name" title={descriptions[task.kind ?? '']}>{formatTaskKindLabel(task.kind)}</h4>
                <span className={`home__task-status ${state.tone}`}>{state.label}</span>
              </div>
              {task.error ? <p className="home__task-message home__background-task-error" title={task.error}>{task.error}</p> : null}
            </div>
            <dl className="home__background-task-schedule">
              <div><dt>下次执行</dt><dd>{getBackgroundTaskSchedule(task)}</dd></div>
              {status === 'running' ? <div><dt>最近心跳</dt><dd>{formatTaskTimestamp(task.heartbeat_at)}</dd></div> : null}
            </dl>
            {task.id ? (
              <div className="home__task-actions">
                <Button variant="neutral" onClick={() => void openTaskDetail(task)}>详情</Button>
                {['queued', 'running', 'retrying', 'failed'].includes(status) ? <Button variant="neutral"
                  title={task.paused ? '恢复后从原进度继续；失败任务恢复后仍需重试' : '正在执行的批次会完成并保存进度，后续批次暂停'}
                  status={busy ? 'loading' : 'normal'}
                  onClick={() => void handleTaskAction(task.id!, task.paused ? 'resume' : 'pause')}>
                  {task.paused ? '恢复任务' : '暂停任务'}
                </Button> : null}
                {!task.paused && ['queued', 'retrying'].includes(status) ? <Button variant="primary" status={busy ? 'loading' : 'normal'} onClick={() => void handleTaskAction(task.id!, 'run-now')}>立即执行</Button> : null}
                {!task.paused && status === 'failed' ? <Button variant="primary" status={busy ? 'loading' : 'normal'} onClick={() => void handleTaskAction(task.id!, 'retry')}>重试</Button> : null}
              </div>
            ) : null}
          </article>
        )
      })}
    </div>
  )
}

export default function BackgroundTaskList(props: BackgroundTaskListProps) {
  const [selectedKind, setSelectedKind] = useState<string | null>(null)
  const groups = groupBackgroundTasks(props.tasks)
  const selected = groups.find((group) => group.key === selectedKind)
  return <>
    <div className="home__background-task-list">
      {groups.length === 0 ? <EmptyState compact kind="tasks" message="暂无后台周期任务" /> : groups.map((group) => {
        if (group.tasks.length === 1) return <TaskCards key={group.key} {...props} tasks={group.tasks} />
        const summary = summarizeBackgroundTasks(group.tasks)
        return <article key={group.key} className={`home__background-task ${summary.hasError ? 'home__background-task--failed' : ''}`}>
          <div className="home__background-task-heading">
            <h4 className="home__task-name" title={descriptions[group.tasks[0].kind ?? '']}>{formatTaskKindLabel(group.tasks[0].kind)}</h4>
            <span className={`home__task-status ${summary.hasError ? 'is-error' : ''}`}>{group.tasks.length} 个任务</span>
          </div>
          <dl className="home__background-task-schedule">
            <div><dt>状态</dt><dd>{summary.states}</dd></div>
            <div><dt>最近待执行</dt><dd>{summary.next ? getBackgroundTaskSchedule(summary.next) : '暂无待执行任务'}</dd></div>
          </dl>
          <div className="home__task-actions"><Button variant="neutral" onClick={() => setSelectedKind(group.key)}>查看任务</Button></div>
        </article>
      })}
    </div>
    <Dialog open={Boolean(selected) && !props.detailOpen} title={`${formatTaskKindLabel(selected?.tasks[0].kind)}任务`}
      description={selected ? `共 ${selected.tasks.length} 个任务，可分别查看详情或调整执行状态。` : undefined}
      size="xl" onClose={() => setSelectedKind(null)}
      actions={[{ key: 'close', label: '关闭', onClick: () => setSelectedKind(null) }]}>
      <div className="home__task-group--background"><TaskCards {...props} tasks={selected?.tasks ?? []} /></div>
    </Dialog>
  </>
}
