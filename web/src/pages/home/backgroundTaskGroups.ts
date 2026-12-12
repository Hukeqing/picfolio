import type { TaskInfo } from './types'
import { getBackgroundTaskState } from './utils.js'

export function groupBackgroundTasks(tasks: TaskInfo[]) {
  const groups = new Map<string, TaskInfo[]>()
  tasks.forEach((task, index) => {
    const key = task.kind || `unknown:${task.id ?? index}`
    const group = groups.get(key) ?? []
    group.push(task)
    groups.set(key, group)
  })
  return Array.from(groups, ([key, members]) => ({ key, tasks: members.sort((a, b) => Number(a.params?.shard_index ?? 0) - Number(b.params?.shard_index ?? 0)) }))
}

export function summarizeBackgroundTasks(tasks: TaskInfo[], now = Date.now() / 1000) {
  const states = new Map<string, number>()
  for (const task of tasks) {
    const label = (task.status ?? '').toLowerCase() === 'failed' ? (task.paused ? '执行异常（已暂停）' : '执行异常') : getBackgroundTaskState(task, now).label
    states.set(label, (states.get(label) ?? 0) + 1)
  }
  const next = tasks.filter((task) => !task.paused && ['queued', 'retrying'].includes((task.status ?? '').toLowerCase()))
    .sort((a, b) => (a.scheduled_at ?? 0) - (b.scheduled_at ?? 0))[0]
  return {
    states: Array.from(states, ([label, count]) => `${label} ${count}`).join(' · '),
    hasError: tasks.some((task) => Boolean(task.error) || (task.status ?? '').toLowerCase() === 'failed' || getBackgroundTaskState(task, now).tone === 'is-error'),
    next
  }
}
