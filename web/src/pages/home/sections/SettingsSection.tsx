import EmptyState from '../../../component/empty-state'
import PageHeaderActions from './PageHeaderActions'
import { copyText } from '../../../utils/clipboard'
import toast from '../../../utils/toast'
import Button from '../../../component/button'
import Checkbox from '../../../component/checkbox'
import Dialog from '../../../component/dialog'
import InputField from '../../../component/input-field'
import ProgressBar from '../../../component/progress-bar'
import BackgroundTaskList from './BackgroundTaskList'
import { FileIndexScanAction, FileIndexScanDetail } from './FileIndexScan'
import JobExecutionConfig from './JobExecutionConfig'
import type {
  ImportCheckResult,
  ImportEagleParams,
  ImportEagleResult,
  CrawlerCheckpoint,
  SnapshotRefreshCheckpoint,
  ThumbnailRefreshCheckpoint,
  ThumbnailRefreshParams,
  ThumbnailRefreshResult,
  ReimportUnsupportedParams,
  ReimportUnsupportedResult,
  TaskInfo,
  TaskProgress
} from '../types'
import {
  formatBooleanLabel,
  formatTaskKindLabel,
  formatTaskStatusLabel,
  formatTaskTriggerLabel,
  formatTaskTimestamp,
  getBackgroundTaskSchedule,
  getBackgroundTaskState,
  isBackgroundTask,
  getTaskKey
} from '../utils'

type SettingsSectionProps = {
  isLoadingSystemVersion: boolean
  systemVersionError: string
  systemVersion: string
  openImportDialog: () => void
  openReimportDialog: () => void
  openThumbnailRefreshDialog: () => void
  canManageCredentials: boolean
  openCredentials: () => void
  isLoadingTasks: boolean
  fetchTasks: () => Promise<void>
  tasksError: string
  tasks: TaskInfo[]
  taskActionLoading: Record<string, boolean>
  handleTaskAction: (taskId: string, action: 'cancel' | 'delete' | 'retry' | 'run-now' | 'pause' | 'resume') => Promise<void>
  taskDetail: TaskInfo | null
  setTaskDetail: (value: TaskInfo | null) => void
  openTaskDetail: (task: TaskInfo) => Promise<void>
  importEagleTaskDetail: { params: ImportEagleParams; result: ImportEagleResult | null } | null
  reimportUnsupportedTaskDetail: {
    params: ReimportUnsupportedParams
    result: ReimportUnsupportedResult | null
  } | null
  isReimportDialogOpen: boolean
  closeReimportDialog: () => void
  isRunningReimport: boolean
  runReimportExecute: () => Promise<void>
  reimportYear: string
  setReimportYear: (value: string) => void
  reimportMonth: string
  setReimportMonth: (value: string) => void
  reimportDay: string
  setReimportDay: (value: string) => void
  reimportError: string
  isThumbnailRefreshDialogOpen: boolean
  closeThumbnailRefreshDialog: () => void
  isRunningThumbnailRefresh: boolean
  runThumbnailRefreshExecute: () => Promise<void>
  thumbnailRefreshStartItemId: string
  setThumbnailRefreshStartItemId: (value: string) => void
  thumbnailRefreshEndItemId: string
  setThumbnailRefreshEndItemId: (value: string) => void
  thumbnailRefreshCreatedAtStart: string
  setThumbnailRefreshCreatedAtStart: (value: string) => void
  thumbnailRefreshCreatedAtEnd: string
  setThumbnailRefreshCreatedAtEnd: (value: string) => void
  thumbnailRefreshError: string
  isImportDialogOpen: boolean
  closeImportDialog: () => void
  isCheckingImport: boolean
  isRunningImport: boolean
  runImportCheck: () => Promise<void>
  runImportExecute: () => Promise<void>
  importRootDir: string
  setImportRootDir: (value: string) => void
  importFolderPrefix: string
  setImportFolderPrefix: (value: string) => void
  skipTagImport: boolean
  setSkipTagImport: (value: boolean) => void
  importError: string
  importCheckResult: ImportCheckResult | null
}

export default function SettingsSection(props: SettingsSectionProps) {
  const {
    isLoadingSystemVersion,
    systemVersionError,
    systemVersion,
    openImportDialog,
    openReimportDialog,
    openThumbnailRefreshDialog,
    canManageCredentials,
    openCredentials,
    isLoadingTasks,
    fetchTasks,
    tasksError,
    tasks,
    taskActionLoading,
    handleTaskAction,
    taskDetail,
    setTaskDetail,
    openTaskDetail,
    importEagleTaskDetail,
    reimportUnsupportedTaskDetail,
    isReimportDialogOpen,
    closeReimportDialog,
    isRunningReimport,
    runReimportExecute,
    reimportYear,
    setReimportYear,
    reimportMonth,
    setReimportMonth,
    reimportDay,
    setReimportDay,
    reimportError,
    isThumbnailRefreshDialogOpen,
    closeThumbnailRefreshDialog,
    isRunningThumbnailRefresh,
    runThumbnailRefreshExecute,
    thumbnailRefreshStartItemId,
    setThumbnailRefreshStartItemId,
    thumbnailRefreshEndItemId,
    setThumbnailRefreshEndItemId,
    thumbnailRefreshCreatedAtStart,
    setThumbnailRefreshCreatedAtStart,
    thumbnailRefreshCreatedAtEnd,
    setThumbnailRefreshCreatedAtEnd,
    thumbnailRefreshError,
    isImportDialogOpen,
    closeImportDialog,
    isCheckingImport,
    isRunningImport,
    runImportCheck,
    runImportExecute,
    importRootDir,
    setImportRootDir,
    importFolderPrefix,
    setImportFolderPrefix,
    skipTagImport,
    setSkipTagImport,
    importError,
    importCheckResult
  } = props

  const backgroundTasks = tasks.filter(isBackgroundTask)
  const oneOffTasks = tasks.filter((task) => !isBackgroundTask(task))
  const activeTaskCount = tasks.filter((task) => {
    const status = (task.status ?? '').toLowerCase()
    return ['running', 'cancel_requested'].includes(status) || (!isBackgroundTask(task) && ['queued', 'retrying'].includes(status))
  }).length
  const failedTaskCount = tasks.filter((task) => (task.status ?? '').toLowerCase() === 'failed').length
  const isEagleImport = (kind?: string) => kind === 'eagle_import' || kind === 'import_eagle'

  return (
    <section className="home__panel home__panel--settings">
      <div className="home__settings-dashboard">
        <PageHeaderActions>
          <div className="home__page-metrics" aria-label="任务概览">
            <span>正在处理 <strong>{activeTaskCount}</strong></span>
            <span className={failedTaskCount > 0 ? 'is-alert' : ''}>需要关注 <strong>{failedTaskCount}</strong></span>
          </div>
          <div className="home__page-primary-actions">
          <div className="home__settings-version-card">
            <Button variant="neutral" status={isLoadingSystemVersion || !systemVersion ? 'disabled' : 'normal'}
              title="复制版本号" aria-label="复制版本号" onClick={() => {
                void copyText(systemVersion).then(
                  () => toast('版本号已复制。', { type: 'success' }),
                  () => toast('复制失败，请手动选择版本号复制。', { type: 'error' })
                )
              }}>版本 {isLoadingSystemVersion ? '加载中...' : systemVersion || '-'} <span aria-hidden="true">⧉</span></Button>
          </div>
            <Button variant="neutral" status={isLoadingTasks ? 'loading' : 'normal'} onClick={() => void fetchTasks()}>刷新</Button>
          </div>
        </PageHeaderActions>
        {systemVersionError ? <p className="home__error">{systemVersionError}</p> : null}
        <section className="home__settings-actions-section">
          <div className="home__settings-action-grid">
            <article className="home__settings-action-card home__settings-action-card--eagle">
              <div className="home__settings-action-mark">EI</div>
              <div className="home__settings-action-copy">
                <h4>Eagle 导入</h4>
                <p>从 Eagle 资料库批量导入图片与标签。</p>
              </div>
              <Button variant="primary" onClick={openImportDialog}>开始导入</Button>
            </article>
            <article className="home__settings-action-card home__settings-action-card--thumbnail-refresh">
              <div className="home__settings-action-mark">TR</div>
              <div className="home__settings-action-copy">
                <h4>重刷缩略图</h4>
                <p>按 ID 或创建时间范围，强制重新生成缩略图。</p>
              </div>
              <Button variant="neutral" onClick={openThumbnailRefreshDialog}>创建重刷任务</Button>
            </article>
            <article className="home__settings-action-card home__settings-action-card--reimport">
              <div className="home__settings-action-mark">RI</div>
              <div className="home__settings-action-copy">
                <h4>不支持类型重导</h4>
                <p>重新识别历史 `.bin` 文件并尝试入库。</p>
              </div>
              <Button variant="neutral" onClick={openReimportDialog}>创建重导任务</Button>
            </article>
            <FileIndexScanAction onCreated={() => void fetchTasks()} />
            {canManageCredentials ? (
              <article className="home__settings-action-card home__settings-action-card--credentials">
                <div className="home__settings-action-mark">ID</div>
                <div className="home__settings-action-copy">
                  <h4>平台凭据</h4>
                  <p>按平台管理登录凭据，一份凭据支持多个键值字段。</p>
                </div>
                <Button variant="neutral" onClick={openCredentials}>管理凭据</Button>
              </article>
            ) : null}
          </div>
        </section>
      </div>
      <section className="home__settings-block home__settings-block--jobs">
        <div className="home__settings-jobs-body">
          {tasksError ? <p className="home__error">{tasksError}</p> : null}
          <div className="home__task-groups" aria-busy={isLoadingTasks}>
            {isLoadingTasks && tasks.length === 0 ? <p className="home__empty">正在加载任务...</p> : (
              <>
                <section className="home__task-group home__task-group--background" aria-labelledby="background-tasks-title">
                  <div className="home__task-group-heading">
                    <h4 id="background-tasks-title">后台周期任务 <span>{backgroundTasks.length}</span></h4>
                    <p>系统持续维护 · 不可取消或删除</p>
                  </div>
                  <BackgroundTaskList detailOpen={Boolean(taskDetail)} tasks={backgroundTasks} taskActionLoading={taskActionLoading} openTaskDetail={openTaskDetail} handleTaskAction={handleTaskAction} />
                </section>
                <section className="home__task-group" aria-labelledby="one-off-tasks-title">
                  <div className="home__task-group-heading">
                    <h4 id="one-off-tasks-title">手动任务记录 <span>{oneOffTasks.length}</span></h4>
                    <p>最近 50 条 · 完成后可清理记录</p>
                  </div>
                  <div className="home__task-list">
                    {oneOffTasks.length === 0 ? <EmptyState compact kind="tasks" message="暂无手动任务，可从上方发起导入或重刷缩略图" /> : oneOffTasks.map((task, index) => {
                      const taskKey = getTaskKey(task, index)
                      const busy = Boolean(taskActionLoading[taskKey])
                      const progressObject =
                        typeof task.progress === 'object' && task.progress !== null
                          ? (task.progress as TaskProgress)
                          : null
                      const progressCurrent = progressObject?.current
                      const progressTotal = progressObject?.total
                      const statusText = (task.status ?? '').toLowerCase()
                      const statusClass =
                        statusText === 'failed' || statusText === 'error'
                          ? 'is-error'
                          : statusText === 'succeeded' || statusText === 'success' || statusText === 'done' || statusText === 'finished' || statusText === 'cancelled'
                            ? 'is-success'
                            : statusText === 'running' || statusText === 'retrying' || statusText === 'cancel_requested'
                              ? 'is-running'
                              : ''
                      const progressStatus =
                        statusText === 'failed' || statusText === 'error'
                          ? 'error'
                          : statusText === 'succeeded' || statusText === 'success' || statusText === 'done' || statusText === 'finished'
                            ? 'success'
                            : statusText === 'running' || statusText === 'retrying' || statusText === 'cancel_requested'
                              ? 'warning'
                              : 'normal'
                      const progressPercent =
                        statusText !== 'queued' &&
                        typeof progressCurrent === 'number' &&
                        typeof progressTotal === 'number' &&
                        progressTotal > 0
                          ? Math.min(100, Math.max(0, Math.round((progressCurrent / progressTotal) * 100)))
                          : null
                      const taskLabel = formatTaskKindLabel(task.kind)
                      const isActive = ['queued', 'running', 'retrying', 'cancel_requested'].includes(statusText)
                      const shortId = task.id ? task.id.slice(0, 8) : '-'
                      const lastExecutionAt = task.finished_at ?? task.started_at
                      const taskError = task.error?.trim() || null

                      return (
                        <article key={taskKey} className={`home__task-row home__task-row--${statusText || 'unknown'}`}>
                          <div className="home__task-main">
                            <div className="home__task-heading">
                              <div>
                                <h4 className="home__task-name">{taskLabel}</h4>
                                {taskError ? <p className="home__task-message">{taskError}</p> : null}
                              </div>
                              <span className={`home__task-status ${statusClass}`}>{formatTaskStatusLabel(task.status)}</span>
                            </div>
                            {progressPercent !== null ? (
                              <ProgressBar
                                value={progressPercent}
                                max={100}
                                size="sm"
                                status={progressStatus}
                                label={`${progressCurrent ?? 0} / ${progressTotal ?? 0}`}
                              />
                            ) : (
                              <div className="home__task-progress-empty">
                                <span>{statusText === 'queued' ? '等待 Worker 领取任务' : isActive ? '尚未报告进度' : '未提供进度信息'}</span>
                              </div>
                            )}
                            <div className="home__task-footer">
                              <span>来源 {formatTaskTriggerLabel(task.trigger_type)}</span>
                              <span>创建于 {formatTaskTimestamp(task.created_at)}</span>
                              {lastExecutionAt ? <span>最近执行于 {formatTaskTimestamp(lastExecutionAt)}</span> : null}
                              {(task.retry_count ?? 0) > 0 ? <span>已重试 {task.retry_count} 次</span> : null}
                              <span title={task.id ?? undefined}>ID {shortId}</span>
                            </div>
                          </div>
                          {task.id !== undefined && task.id !== null ? (
                            <div className="home__task-actions">
                              <Button variant="primary" onClick={() => void openTaskDetail(task)}>详情</Button>
                              {isActive ? (
                                <Button variant="neutral" status={busy ? 'loading' : 'normal'} disabled={statusText === 'cancel_requested'} onClick={() => void handleTaskAction(String(task.id), 'cancel')}>
                                  {statusText === 'cancel_requested' ? '取消中' : '取消'}
                                </Button>
                              ) : null}
                              {statusText === 'failed' ? (
                                <Button variant="neutral" status={busy ? 'loading' : 'normal'} onClick={() => void handleTaskAction(String(task.id), 'retry')}>
                                  重试
                                </Button>
                              ) : null}
                              {['queued', 'retrying'].includes(statusText) ? (
                                <Button variant="neutral" status={busy ? 'loading' : 'normal'} onClick={() => void handleTaskAction(String(task.id), 'run-now')}>
                                  立即执行
                                </Button>
                              ) : null}
                              {['succeeded', 'failed', 'cancelled'].includes(statusText) ? (
                                <Button variant="danger" status={busy ? 'loading' : 'normal'} onClick={() => void handleTaskAction(String(task.id), 'delete')}>
                                  删除
                                </Button>
                              ) : null}
                            </div>
                          ) : null}
                        </article>
                      )
                    })}
                  </div>
                </section>
              </>
            )}
          </div>
        </div>
      </section>
      <Dialog
        open={taskDetail !== null}
        title={
          isEagleImport(taskDetail?.kind)
            ? 'Eagle 导入任务'
            : taskDetail?.kind === 'reimport_unsupported'
              ? '不支持类型重导任务'
              : taskDetail?.kind === 'crawler' ? '内容收集'
                : taskDetail?.kind === 'generate_missing_snapshots'
                  ? '缩略图刷新'
                  : taskDetail?.kind === 'refresh_thumbnails'
                    ? '重刷缩略图任务'
                    : taskDetail?.kind === 'scan_file_index' ? '文件索引扫描' : '任务详情'
        }
        description={
          taskDetail
            ? `任务 ID ${taskDetail.id ?? '-'} · ${isBackgroundTask(taskDetail) ? '后台周期任务' : '一次性任务'}`
            : undefined
        }
        onClose={() => setTaskDetail(null)}
        size="lg"
        actions={[
          {
            key: 'close',
            label: '关闭',
            variant: 'primary',
            onClick: () => setTaskDetail(null)
          }
        ]}
      >
        {taskDetail ? (
          <div className="home__task-detail">
            <section className="home__task-detail-block">
              <h3 className="home__task-detail-title">任务信息</h3>
              <div className="home__task-detail-grid">
                <div className="home__task-detail-item">
                  <span>ID</span>
                  <strong>{taskDetail.id ?? '-'}</strong>
                </div>
                <div className="home__task-detail-item">
                  <span>任务类型</span>
                  <strong>{formatTaskKindLabel(taskDetail.kind)}</strong>
                </div>
                <div className="home__task-detail-item">
                  <span>当前状态</span>
                  <strong>{isBackgroundTask(taskDetail) ? getBackgroundTaskState(taskDetail).label : formatTaskStatusLabel(taskDetail.status)}</strong>
                </div>
                <div className="home__task-detail-item">
                  <span>发起方式</span>
                  <strong>{formatTaskTriggerLabel(taskDetail.trigger_type)}</strong>
                </div>
                {isBackgroundTask(taskDetail) ? (
                  <>
                    <div className="home__task-detail-item"><span>任务类别</span><strong>后台周期任务 · 持续调度</strong></div>
                    <div className="home__task-detail-item"><span>下次执行</span><strong>{getBackgroundTaskSchedule(taskDetail)}</strong></div>
                    <div className="home__task-detail-item"><span>Worker 心跳</span><strong>{formatTaskTimestamp(taskDetail.heartbeat_at)}</strong></div>
                  </>
                ) : null}
                <div className="home__task-detail-item">
                  <span>创建时间</span>
                  <strong>{formatTaskTimestamp(taskDetail.created_at)}</strong>
                </div>
                <div className="home__task-detail-item">
                  <span>{isBackgroundTask(taskDetail) ? '首次启动' : '开始执行'}</span>
                  <strong>{formatTaskTimestamp(taskDetail.started_at)}</strong>
                </div>
                {!isBackgroundTask(taskDetail) ? <div className="home__task-detail-item">
                  <span>结束执行</span>
                  <strong>{formatTaskTimestamp(taskDetail.finished_at)}</strong>
                </div> : null}
              </div>
            </section>
            <JobExecutionConfig key={taskDetail.id} task={taskDetail} onSaved={(updated) => { setTaskDetail(updated); void fetchTasks() }} />
            {isEagleImport(taskDetail.kind) && importEagleTaskDetail ? (
              <>
                <section className="home__task-detail-block">
                  <h3 className="home__task-detail-title">导入参数</h3>
                  <div className="home__task-kv">
                    <div className="home__task-kv-row">
                      <span>root_dir</span>
                      <strong>{importEagleTaskDetail.params.root_dir ?? '-'}</strong>
                    </div>
                    <div className="home__task-kv-row">
                      <span>folder_prefix</span>
                      <strong>{importEagleTaskDetail.params.folder_prefix ?? '-'}</strong>
                    </div>
                    <div className="home__task-kv-row">
                      <span>skip_tag_import</span>
                      <strong>{formatBooleanLabel(importEagleTaskDetail.params.skip_tag_import)}</strong>
                    </div>
                    <div className="home__task-kv-row">
                      <span>action</span>
                      <strong>{importEagleTaskDetail.params.action ?? '-'}</strong>
                    </div>
                  </div>
                </section>
                {taskDetail.error ? (
                  <section className="home__task-detail-block">
                    <h3 className="home__task-detail-title">任务错误</h3>
                    <div className="home__task-error-banner">{taskDetail.error}</div>
                  </section>
                ) : null}
                <section className="home__task-detail-block">
                  <h3 className="home__task-detail-title">导入结果</h3>
                  {importEagleTaskDetail.result ? (
                    <>
                      <div className="home__task-stat-grid home__task-stat-grid--eagle-result">
                        <div className="home__task-stat">
                          <span>已导入</span>
                          <strong>{importEagleTaskDetail.result.items_imported ?? 0}</strong>
                        </div>
                        <div className="home__task-stat is-danger">
                          <span>导入失败</span>
                          <strong>{importEagleTaskDetail.result.item_failed ?? 0}</strong>
                        </div>
                        <div className="home__task-stat">
                          <span>跳过已删</span>
                          <strong>{importEagleTaskDetail.result.items_skipped_deleted ?? 0}</strong>
                        </div>
                        <div className="home__task-stat is-warning">
                          <span>缺失元数据</span>
                          <strong>{importEagleTaskDetail.result.items_missing_metadata ?? 0}</strong>
                        </div>
                        <div className="home__task-stat is-warning">
                          <span>缺失文件</span>
                          <strong>{importEagleTaskDetail.result.items_missing_file ?? 0}</strong>
                        </div>
                        <div className="home__task-stat is-warning">
                          <span>缺失标签</span>
                          <strong>{importEagleTaskDetail.result.tag_missing ?? 0}</strong>
                        </div>
                        <div className="home__task-stat is-danger">
                          <span>标签绑定失败</span>
                          <strong>{importEagleTaskDetail.result.tag_bind_failed ?? 0}</strong>
                        </div>
                      </div>
                      <div className="home__task-subsection">
                        <h4 className="home__task-subtitle">标签导入详情</h4>
                        <div className="home__task-kv">
                          <div className="home__task-kv-row">
                            <span>created</span>
                            <strong>{importEagleTaskDetail.result.tag_import?.created ?? 0}</strong>
                          </div>
                          <div className="home__task-kv-row">
                            <span>existing</span>
                            <strong>{importEagleTaskDetail.result.tag_import?.existing ?? 0}</strong>
                          </div>
                          <div className="home__task-kv-row">
                            <span>reactivated</span>
                            <strong>{importEagleTaskDetail.result.tag_import?.reactivated ?? 0}</strong>
                          </div>
                          <div className="home__task-kv-row">
                            <span>input_duplicates</span>
                            <strong>{importEagleTaskDetail.result.tag_import?.input_duplicates ?? 0}</strong>
                          </div>
                          <div className="home__task-kv-row">
                            <span>skipped_empty</span>
                            <strong>{importEagleTaskDetail.result.tag_import?.skipped_empty ?? 0}</strong>
                          </div>
                          <div className="home__task-kv-row">
                            <span>folder_nodes</span>
                            <strong>{importEagleTaskDetail.result.tag_import?.folder_nodes ?? 0}</strong>
                          </div>
                          <div className="home__task-kv-row">
                            <span>tag_groups</span>
                            <strong>{importEagleTaskDetail.result.tag_import?.tag_groups ?? 0}</strong>
                          </div>
                        </div>
                      </div>
                      <div className="home__task-subsection">
                        <h4 className="home__task-subtitle">错误明细</h4>
                        {importEagleTaskDetail.result.errors?.length ? (
                          <div className="home__task-error-list">
                            {importEagleTaskDetail.result.errors.map((entry, index) => (
                              <div key={`${index}-${entry}`} className="home__task-error-item">
                                {entry}
                              </div>
                            ))}
                          </div>
                        ) : (
                          <p className="home__settings-note">无错误。</p>
                        )}
                      </div>
                    </>
                  ) : (
                    <p className="home__settings-note">任务尚未完成，暂无结果。</p>
                  )}
                </section>
              </>
            ) : taskDetail.kind === 'crawler' ? (
              <CrawlerTaskDetail task={taskDetail}/>
            ) : taskDetail.kind === 'dispatch_events' ? (
              <EventDispatchTaskDetail task={taskDetail} />
            ) : taskDetail.kind === 'generate_missing_snapshots' ? (
              <SnapshotRefreshTaskDetail task={taskDetail} />
            ) : taskDetail.kind === 'refresh_thumbnails' ? (
              <ThumbnailRefreshTaskDetail task={taskDetail} />
            ) : taskDetail.kind === 'scan_file_index' ? (
              <FileIndexScanDetail task={taskDetail} />
            ) : taskDetail.kind === 'reimport_unsupported' && reimportUnsupportedTaskDetail ? (
              <>
                <section className="home__task-detail-block">
                  <h3 className="home__task-detail-title">任务参数</h3>
                  <div className="home__task-kv">
                    <div className="home__task-kv-row">
                      <span>year</span>
                      <strong>{reimportUnsupportedTaskDetail.params.year ?? '-'}</strong>
                    </div>
                    <div className="home__task-kv-row">
                      <span>month</span>
                      <strong>{reimportUnsupportedTaskDetail.params.month ?? '-'}</strong>
                    </div>
                    <div className="home__task-kv-row">
                      <span>day</span>
                      <strong>{reimportUnsupportedTaskDetail.params.day ?? '-'}</strong>
                    </div>
                    <div className="home__task-kv-row">
                      <span>action</span>
                      <strong>{reimportUnsupportedTaskDetail.params.action ?? '-'}</strong>
                    </div>
                  </div>
                </section>
                {taskDetail.error ? (
                  <section className="home__task-detail-block">
                    <h3 className="home__task-detail-title">任务错误</h3>
                    <div className="home__task-error-banner">{taskDetail.error}</div>
                  </section>
                ) : null}
                <section className="home__task-detail-block">
                  <h3 className="home__task-detail-title">重导结果</h3>
                  {reimportUnsupportedTaskDetail.result ? (
                    <>
                      <div className="home__task-stat-grid home__task-stat-grid--compact">
                        <div className="home__task-stat">
                          <span>扫描到 .bin</span>
                          <strong>{reimportUnsupportedTaskDetail.result.scanned ?? 0}</strong>
                        </div>
                        <div className="home__task-stat is-success">
                          <span>重新导入成功</span>
                          <strong>{reimportUnsupportedTaskDetail.result.reimported ?? 0}</strong>
                        </div>
                      </div>
                      <div className="home__task-subsection">
                        <h4 className="home__task-subtitle">错误明细</h4>
                        {reimportUnsupportedTaskDetail.result.errors?.length ? (
                          <div className="home__task-error-list">
                            {reimportUnsupportedTaskDetail.result.errors.map((entry, index) => (
                              <div key={`${index}-${entry}`} className="home__task-error-item">
                                {entry}
                              </div>
                            ))}
                          </div>
                        ) : (
                          <p className="home__settings-note">无错误。</p>
                        )}
                      </div>
                    </>
                  ) : (
                    <p className="home__settings-note">任务尚未完成，暂无结果。</p>
                  )}
                </section>
              </>
            ) : (
              <section className="home__task-detail-block">
                <h3 className="home__task-detail-title">任务数据</h3>
                <pre className="home__settings-result">{JSON.stringify(taskDetail, null, 2)}</pre>
              </section>
            )}
          </div>
        ) : null}
      </Dialog>
      <Dialog
        open={isThumbnailRefreshDialogOpen}
        title="重刷缩略图"
        description="按条件强制重新生成已选图片的缩略图；留空表示不限制该条件。"
        onClose={closeThumbnailRefreshDialog}
        closeOnOverlay={!isRunningThumbnailRefresh}
        closeOnEsc={!isRunningThumbnailRefresh}
        actions={[
          {
            key: 'close',
            label: '关闭',
            variant: 'neutral',
            status: isRunningThumbnailRefresh ? 'disabled' : 'normal',
            onClick: closeThumbnailRefreshDialog
          },
          {
            key: 'start',
            label: '创建任务',
            variant: 'primary',
            status: isRunningThumbnailRefresh ? 'loading' : 'normal',
            onClick: () => void runThumbnailRefreshExecute()
          }
        ]}
      >
        <div className="home__settings-form home__settings-form--double">
          <InputField
            type="number"
            value={thumbnailRefreshStartItemId}
            onChange={(event) => setThumbnailRefreshStartItemId(event.target.value)}
            placeholder="可选，例如 120"
            leftText="起始 ID"
            status={isRunningThumbnailRefresh ? 'disabled' : 'normal'}
          />
          <InputField
            type="number"
            value={thumbnailRefreshEndItemId}
            onChange={(event) => setThumbnailRefreshEndItemId(event.target.value)}
            placeholder="可选，例如 260"
            leftText="结束 ID"
            status={isRunningThumbnailRefresh ? 'disabled' : 'normal'}
          />
          <InputField
            type="date"
            value={thumbnailRefreshCreatedAtStart}
            onChange={(event) => setThumbnailRefreshCreatedAtStart(event.target.value)}
            leftText="创建时间起"
            status={isRunningThumbnailRefresh ? 'disabled' : 'normal'}
          />
          <InputField
            type="date"
            value={thumbnailRefreshCreatedAtEnd}
            onChange={(event) => setThumbnailRefreshCreatedAtEnd(event.target.value)}
            leftText="创建时间止"
            status={isRunningThumbnailRefresh ? 'disabled' : 'normal'}
          />
          {thumbnailRefreshError ? <p className="home__error">{thumbnailRefreshError}</p> : null}
        </div>
        <p className="home__settings-note">
          ID 与创建时间会同时生效。任务创建后会固定当前范围上界，新入库图片不会插入这次扫描。
        </p>
      </Dialog>
      <Dialog
        open={isReimportDialogOpen}
        title="不支持类型重导"
        description="year 必填；month、day 可选；填写 day 时必须同时填写 month。"
        onClose={closeReimportDialog}
        closeOnOverlay={!isRunningReimport}
        closeOnEsc={!isRunningReimport}
        actions={[
          {
            key: 'close',
            label: '关闭',
            variant: 'neutral',
            status: isRunningReimport ? 'disabled' : 'normal',
            onClick: closeReimportDialog
          },
          {
            key: 'start',
            label: '开始重导',
            variant: 'primary',
            status: isRunningReimport ? 'loading' : 'normal',
            onClick: () => void runReimportExecute()
          }
        ]}
      >
        <div className="home__settings-form home__settings-form--triple">
          <InputField
            value={reimportYear}
            onChange={(event) => setReimportYear(event.target.value)}
            placeholder="例如 2026"
            leftText="year"
            status={isRunningReimport ? 'disabled' : 'normal'}
          />
          <InputField
            value={reimportMonth}
            onChange={(event) => setReimportMonth(event.target.value)}
            placeholder="可选，例如 3"
            leftText="month"
            status={isRunningReimport ? 'disabled' : 'normal'}
          />
          <InputField
            value={reimportDay}
            onChange={(event) => setReimportDay(event.target.value)}
            placeholder="可选，例如 20"
            leftText="day"
            status={isRunningReimport ? 'disabled' : 'normal'}
          />
          {reimportError ? <p className="home__error">{reimportError}</p> : null}
        </div>
        <p className="home__settings-note">
          任务会扫描对应日期目录中的 .bin 文件；仍不支持的文件会保留并跳过。
        </p>
      </Dialog>
      <Dialog
        open={isImportDialogOpen}
        title="Eagle 导入"
        description="填写根目录与前缀，先检查再启动导入任务。"
        onClose={closeImportDialog}
        closeOnOverlay={!isCheckingImport && !isRunningImport}
        closeOnEsc={!isCheckingImport && !isRunningImport}
        actions={[
          {
            key: 'close',
            label: '关闭',
            variant: 'neutral',
            status: isCheckingImport || isRunningImport ? 'disabled' : 'normal',
            onClick: closeImportDialog
          },
          {
            key: 'check',
            label: '检查导入',
            variant: 'neutral',
            status: isCheckingImport ? 'loading' : 'normal',
            onClick: () => void runImportCheck()
          },
          {
            key: 'start',
            label: '开始导入',
            variant: 'primary',
            status: isRunningImport ? 'loading' : 'normal',
            onClick: () => void runImportExecute()
          }
        ]}
      >
        <div className="home__settings-form">
          <InputField
            value={importRootDir}
            onChange={(event) => setImportRootDir(event.target.value)}
            placeholder="例如 /imports/example.library"
            leftText="root_dir"
            status={isCheckingImport || isRunningImport ? 'disabled' : 'normal'}
          />
          <InputField
            value={importFolderPrefix}
            onChange={(event) => setImportFolderPrefix(event.target.value)}
            placeholder="例如 EXAMPLE"
            leftText="folder_prefix"
            status={isCheckingImport || isRunningImport ? 'disabled' : 'normal'}
          />
          <Checkbox className="home__settings-checkbox" checked={skipTagImport}
            disabled={isCheckingImport || isRunningImport} onChange={setSkipTagImport}
            label="跳过标签导入（仅绑定已存在标签）" />
          {importError ? <p className="home__error">{importError}</p> : null}
        </div>
        {importCheckResult ? (
          <div className="home__import-summary">
            <div className="home__import-row">
              <span>总图片数量</span>
              <span>{importCheckResult.items_total}</span>
            </div>
            <div className="home__import-row">
              <span>总标签数量</span>
              <span>{importCheckResult.tag_total}</span>
            </div>
          </div>
        ) : (
          <p className="home__settings-note">检查结果将显示在这里。</p>
        )}
      </Dialog>
    </section>
  )
}

function EventDispatchTaskDetail({ task }: { task: TaskInfo }) {
  const processed = task.checkpoint?.processed
  const updatedAt = task.checkpoint?.updated_at

  return (
    <section className="home__task-detail-block">
      <h3 className="home__task-detail-title">调度状态</h3>
      <div className="home__task-kv">
        <div className="home__task-kv-row"><span>最近一批处理事件</span><strong>{typeof processed === 'number' ? processed : '—'}</strong></div>
        <div className="home__task-kv-row"><span>最近更新时间</span><strong>{typeof updatedAt === 'number' ? formatTaskTimestamp(updatedAt / 1000) : '—'}</strong></div>
      </div>
      <p className="home__settings-note">这里只显示最近一批处理情况；事件的详细执行记录可在渠道页面查看。</p>
      {task.error ? <div className="home__task-error-banner">{task.error}</div> : null}
    </section>
  )
}

function CrawlerTaskDetail({task}:{task:TaskInfo}) {
 const cp=(task.checkpoint??{}) as CrawlerCheckpoint
 return <section className="home__task-detail-block"><h3 className="home__task-detail-title">收集状态</h3>
 <div className="home__task-kv">
 <div className="home__task-kv-row"><span>下次收集</span><strong>{formatTaskTimestamp(task.scheduled_at ?? cp.next_run_at)}</strong></div>
 <div className="home__task-kv-row"><span>最近发现 / 累计链接</span><strong>{cp.last_discovered??0} / {cp.discovered_total??0}</strong></div>
 <div className="home__task-kv-row"><span>最近处理 / 累计轮次</span><strong>{cp.last_processed??0} / {cp.processed_total??0}</strong></div>
 {Object.entries(cp.provider_backoff??{}).map(([provider,value])=><div className="home__task-kv-row" key={provider}><span>{provider} 退避至</span><strong>{formatTaskTimestamp(value.retry_at)} · {value.error_code}</strong></div>)}
 </div><p className="home__settings-note">动态同步设置和账号状态在“平台凭据 → 动态收集”中管理；每轮先发现作品，再立即解析、下载，共用一个执行周期。</p>
 {task.error?<div className="home__task-error-banner">{task.error}</div>:null}</section>
}

function SnapshotRefreshTaskDetail({ task }: { task: TaskInfo }) {
  const checkpoint = (task.checkpoint ?? {}) as SnapshotRefreshCheckpoint
  const processed = checkpoint.processed ?? 0
  const total = checkpoint.total ?? 0
  const failures = checkpoint.failures ?? []
  const retryingFailures = failures.filter((failure) => !failure.abandoned)
  const abandonedFailures = failures.filter((failure) => failure.abandoned)

  return (
    <>
      <section className="home__task-detail-block">
        <h3 className="home__task-detail-title">本轮统计</h3>
        <p className="home__settings-note">系统持续补齐缺失缩略图；以下仅为本轮统计，不代表长期任务的完成进度。</p>
        <div className="home__task-stat-grid home__task-stat-grid--snapshot-summary">
          <div className="home__task-stat"><span>本轮已扫描</span><strong>{processed}</strong></div>
          <div className="home__task-stat"><span>本轮总数</span><strong>{total}</strong></div>
          <div className={`home__task-stat ${retryingFailures.length > 0 ? 'is-warning' : 'is-success'}`}><span>待重试</span><strong>{retryingFailures.length}</strong></div>
          <div className={`home__task-stat ${abandonedFailures.length > 0 ? 'is-danger' : ''}`}><span>已放弃</span><strong>{abandonedFailures.length}</strong></div>
        </div>
      </section>
      <section className="home__task-detail-block">
        <h3 className="home__task-detail-title">扫描位置</h3>
        <div className="home__task-kv">
          <div className="home__task-kv-row"><span>扫描游标</span><strong>{checkpoint.last_item_id ?? '-'}</strong></div>
        </div>
      </section>
      {failures.length > 0 ? (
        <section className="home__task-detail-block">
          <h3 className="home__task-detail-title">异常项目</h3>
          <div className="home__task-error-list">
            {failures.map((failure, index) => (
              <div key={`${failure.item_id ?? index}-${failure.attempts ?? 0}`} className="home__task-error-item">
                项目 #{failure.item_id ?? '-'} · 已尝试 {failure.attempts ?? 0} 次 · {failure.abandoned ? '已放弃' : '等待重试'}{failure.error ? ` · ${failure.error}` : ''}
              </div>
            ))}
          </div>
        </section>
      ) : null}
      {task.error ? (
        <section className="home__task-detail-block">
          <h3 className="home__task-detail-title">任务错误</h3>
          <div className="home__task-error-banner">{task.error}</div>
        </section>
      ) : null}
    </>
  )
}

function ThumbnailRefreshTaskDetail({ task }: { task: TaskInfo }) {
  const params = (task.params ?? {}) as ThumbnailRefreshParams
  const checkpoint = (task.checkpoint ?? {}) as ThumbnailRefreshCheckpoint
  const result = (task.result ?? null) as ThumbnailRefreshResult | null
  const total = result?.total ?? checkpoint.total ?? 0
  const refreshed = result?.refreshed ?? checkpoint.refreshed ?? 0
  const failures = checkpoint.failures ?? []

  return (
    <>
      <section className="home__task-detail-block">
        <h3 className="home__task-detail-title">目标条件</h3>
        <p className="home__settings-note">任务创建时已固定目标上界；后续入库的图片不会加入本次重刷。</p>
        <div className="home__task-kv">
          <div className="home__task-kv-row"><span>ID 范围</span><strong>{formatThumbnailRefreshIdRange(params)}</strong></div>
          <div className="home__task-kv-row"><span>创建时间范围</span><strong>{formatThumbnailRefreshTimeRange(params)}</strong></div>
          <div className="home__task-kv-row"><span>固定上界 ID</span><strong>{params.upper_item_id ?? '-'}</strong></div>
        </div>
      </section>
      <section className="home__task-detail-block">
        <h3 className="home__task-detail-title">重刷进度</h3>
        <div className="home__task-stat-grid home__task-stat-grid--compact">
          <div className="home__task-stat"><span>目标图片</span><strong>{total}</strong></div>
          <div className="home__task-stat is-success"><span>已重刷</span><strong>{refreshed}</strong></div>
          <div className={`home__task-stat ${failures.length > 0 ? 'is-danger' : ''}`}><span>待处理失败</span><strong>{failures.length}</strong></div>
        </div>
        <div className="home__task-kv">
          <div className="home__task-kv-row"><span>扫描游标</span><strong>{checkpoint.last_item_id ?? '-'}</strong></div>
          <div className="home__task-kv-row"><span>已扫描</span><strong>{checkpoint.processed ?? 0}</strong></div>
        </div>
      </section>
      {failures.length > 0 ? (
        <section className="home__task-detail-block">
          <h3 className="home__task-detail-title">失败项目</h3>
          <p className="home__settings-note">点击任务列表的“重试”会优先重新处理以下项目。</p>
          <div className="home__task-error-list">
            {failures.map((failure, index) => (
              <div key={`${failure.item_id ?? index}-${failure.attempts ?? 0}`} className="home__task-error-item">
                项目 #{failure.item_id ?? '-'} · 已尝试 {failure.attempts ?? 0} 次{failure.error ? ` · ${failure.error}` : ''}
              </div>
            ))}
          </div>
        </section>
      ) : null}
      {task.error ? (
        <section className="home__task-detail-block">
          <h3 className="home__task-detail-title">任务错误</h3>
          <div className="home__task-error-banner">{task.error}</div>
        </section>
      ) : null}
    </>
  )
}

function formatThumbnailRefreshIdRange(params: ThumbnailRefreshParams): string {
  const start = params.start_item_id ?? null
  const end = params.end_item_id ?? null
  if (start === null && end === null) return '不限'
  return `${start ?? '最小 ID'} ～ ${end ?? '最大 ID'}`
}

function formatThumbnailRefreshTimeRange(params: ThumbnailRefreshParams): string {
  const start = params.created_at_start ? formatTaskTimestamp(params.created_at_start) : null
  const end = params.created_at_end ? formatTaskTimestamp(params.created_at_end) : null
  if (!start && !end) return '不限'
  return `${start ?? '最早'} ～ ${end ?? '最晚'}`
}
