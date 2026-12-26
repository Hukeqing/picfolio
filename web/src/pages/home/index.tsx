import { PageHeaderActionsContext } from './sections/PageHeaderActions'
import { useCallback, useEffect, useMemo, useState } from 'react'
import NavMenu, { type NavMenuItem } from '../../component/nav-menu'
import NavigationIcon from './sections/NavigationIcon'
import Logo from '../../component/logo'
import type { SelectFieldOption } from '../../component/select-field'
import request from '../../utils/request'
import toast from '../../utils/toast'
import { usePicturesSection } from './hooks/usePicturesSection'
import { useTagWorkspace } from './hooks/useTagWorkspace'
import PicturesSection from './sections/PicturesSection'
import SettingsSection from './sections/SettingsSection'
import CredentialsDialog from './sections/CredentialsDialog'
import TagsSection from './sections/TagsSection'
import EditTagDialog from './sections/EditTagDialog'
import type { EditTagMode } from './sections/EditTagDialog'
import IntakesSection from './sections/IntakesSection'
import ChannelsSection from '../channels'
import type { View as ChannelView } from '../channels/types'
import SimilarSection from './sections/SimilarSection'
import TrashSection from './sections/TrashSection'
import UserSection from './sections/UserSection'
import type { HomePageProps, ImportCheckResult, ImportEagleParams, ImportEagleResult, JobListResponse, ReimportUnsupportedParams, ReimportUnsupportedResult, TagTreeNode, TaskInfo } from './types'
import {
  collectLeafKeys,
  findTagPath,
  buildFilterSearch,
  pathToNavKey,
  parseFiltersFromSearch,
  replacePictureTagFilter,
  roleOptions,
  toDayBoundaryUnixSeconds,
  toNavMenuItems,
  toTagOptions
} from './utils'
import './style.css'

const JOB_POLL_INTERVAL_MS = 30_000

const HomePage = ({ onNavigate, currentUser, pathname, onLogout, onLoginSuccess }: HomePageProps) => {
  const userLabel = useMemo(() => {
    if (!currentUser) return '当前用户'
    return `${currentUser.username} (${currentUser.role})`
  }, [currentUser])
  const contentNavItems = useMemo(() => toNavMenuItems(currentUser?.menu ?? []), [currentUser?.menu])
  const userNavItem = useMemo(() => ({ key: 'me', label: userLabel, icon: <NavigationIcon name="user" /> }), [userLabel])
  const navItems = useMemo<NavMenuItem[]>(() => [userNavItem, ...contentNavItems.map(item => {
    if (item.key === 'intakes') return { ...item, icon: <NavigationIcon name="intakes" />, children: [
      { key: 'intakes?view=pending', label: '待确认', icon: <NavigationIcon name="pending" /> }, { key: 'intakes?view=history', label: '历史', icon: <NavigationIcon name="history" /> }
    ] }
    if (item.key === 'channels' && currentUser?.allowed_actions?.includes('manage_channels')) return { ...item, icon: <NavigationIcon name="channels" />, children: [
      { key: 'channels?view=connections', label: '渠道配置', icon: <NavigationIcon name="connections" /> }, { key: 'channels?view=events', label: '执行记录', icon: <NavigationIcon name="events" /> }
    ] }
    if (item.key === 'pictures' || item.key === 'tags' || item.key === 'similar' || item.key === 'trash' || item.key === 'settings' || item.key === 'channels') {
      return { ...item, icon: <NavigationIcon name={item.key} /> }
    }
    return item
  })], [userNavItem, contentNavItems, currentUser?.allowed_actions])
  const contentLeafKeys = useMemo(() => collectLeafKeys(contentNavItems), [contentNavItems])
  const leafMenuKeys = useMemo(() => {
    const keys = new Set(['me', ...contentLeafKeys])
    return Array.from(keys)
  }, [contentLeafKeys])
  const defaultMenuKey = contentLeafKeys[0] ?? 'pictures'
  const activeKey = useMemo(() => pathToNavKey(pathname, defaultMenuKey), [pathname, defaultMenuKey])
  const [search, setSearch] = useState(() => window.location.search)
  useEffect(() => {
    const syncSearch = () => setSearch(window.location.search)
    window.addEventListener('popstate', syncSearch)
    return () => window.removeEventListener('popstate', syncSearch)
  }, [])
  useEffect(() => { setSearch(window.location.search) }, [pathname])
  const queryView = new URLSearchParams(search).get('view')
  const intakeView = queryView === 'history' ? 'history' : 'pending'
  const channelView: ChannelView = queryView === 'events' ? 'events' : 'connections'
  const navigateView = (key: string, view: string) => {
    const path = `/${key}?view=${view}`
    onNavigate(path)
    setSearch(`?view=${view}`)
    setIsNavDrawerOpen(false)
  }
  const activeNavKey = activeKey === 'intakes' ? `intakes?view=${intakeView}`
    : activeKey === 'channels' ? `channels?view=${channelView}` : activeKey
  const selectNavItem = (key: string) => {
    const [page, query] = key.split('?')
    if (query) navigateView(page, new URLSearchParams(query).get('view') ?? '')
    else {
      onNavigate(`/${key}`)
      setIsNavDrawerOpen(false)
    }
  }
  const [isRailExpanded, setIsRailExpanded] = useState(false)
  const [isNavDrawerOpen, setIsNavDrawerOpen] = useState(false)
  useEffect(() => {
    if (!isNavDrawerOpen) return
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return
      event.preventDefault()
      event.stopPropagation()
      setIsNavDrawerOpen(false)
    }
    window.addEventListener('keydown', closeOnEscape, true)
    return () => window.removeEventListener('keydown', closeOnEscape, true)
  }, [isNavDrawerOpen])
  const [pageHeaderActionsHost, setPageHeaderActionsHost] = useState<HTMLDivElement | null>(null)
  const pageHeader = useMemo(() => {
    if (activeKey === 'me') {
      return { title: '当前用户', subtitle: '个人资料与权限概览' }
    }
    if (activeKey === 'tags') {
      return { title: '标签', subtitle: '' }
    }
    if (activeKey === 'settings') {
      return { title: '设置', subtitle: '导入与后台任务管理' }
    }
    if (activeKey === 'channels') return { title: '渠道', subtitle: 'Telegram Bot、频道与推送订阅' }
    if (activeKey === 'intakes') {
      return { title: '收集', subtitle: '关注动态、待确认内容与导入历史' }
    }
    if (activeKey === 'similar') return { title: '相似图片', subtitle: '' }
    if (activeKey === 'trash') {
      return { title: '回收站', subtitle: '恢复或永久清理已删除图片' }
    }
    return { title: '拾绘 Picfolio', subtitle: 'Web Console' }
  }, [activeKey])

  const [tagOptions, setTagOptions] = useState<SelectFieldOption[]>([])
  const [tagTree, setTagTree] = useState<TagTreeNode[]>([])
  const [isLoadingTags, setIsLoadingTags] = useState(false)
  const [isImportDialogOpen, setIsImportDialogOpen] = useState(false)
  const [importRootDir, setImportRootDir] = useState('')
  const [importFolderPrefix, setImportFolderPrefix] = useState('')
  const [skipTagImport, setSkipTagImport] = useState(false)
  const [importError, setImportError] = useState('')
  const [importCheckResult, setImportCheckResult] = useState<ImportCheckResult | null>(null)
  const [isCheckingImport, setIsCheckingImport] = useState(false)
  const [isRunningImport, setIsRunningImport] = useState(false)
  const [isReimportDialogOpen, setIsReimportDialogOpen] = useState(false)
  const [reimportYear, setReimportYear] = useState('')
  const [reimportMonth, setReimportMonth] = useState('')
  const [reimportDay, setReimportDay] = useState('')
  const [reimportError, setReimportError] = useState('')
  const [isRunningReimport, setIsRunningReimport] = useState(false)
  const [isThumbnailRefreshDialogOpen, setIsThumbnailRefreshDialogOpen] = useState(false)
  const [thumbnailRefreshStartItemId, setThumbnailRefreshStartItemId] = useState('')
  const [thumbnailRefreshEndItemId, setThumbnailRefreshEndItemId] = useState('')
  const [thumbnailRefreshCreatedAtStart, setThumbnailRefreshCreatedAtStart] = useState('')
  const [thumbnailRefreshCreatedAtEnd, setThumbnailRefreshCreatedAtEnd] = useState('')
  const [thumbnailRefreshError, setThumbnailRefreshError] = useState('')
  const [isRunningThumbnailRefresh, setIsRunningThumbnailRefresh] = useState(false)
  const [tasks, setTasks] = useState<TaskInfo[]>([])
  const [tasksError, setTasksError] = useState('')
  const [isLoadingTasks, setIsLoadingTasks] = useState(false)
  const [taskActionLoading, setTaskActionLoading] = useState<Record<string, boolean>>({})
  const [taskDetail, setTaskDetail] = useState<TaskInfo | null>(null)
  const [systemVersion, setSystemVersion] = useState('')
  const [systemVersionError, setSystemVersionError] = useState('')
  const [isLoadingSystemVersion, setIsLoadingSystemVersion] = useState(false)
  const [tagFormName, setTagFormName] = useState('')
  const [tagFormAliases, setTagFormAliases] = useState<string[]>([])
  const [tagFormParentId, setTagFormParentId] = useState<number | null>(null)
  const [isTagParentLocked, setIsTagParentLocked] = useState(false)
  const [isAddingTag, setIsAddingTag] = useState(false)
  const [isTagDialogOpen, setIsTagDialogOpen] = useState(false)
  const [isEditTagDialogOpen, setIsEditTagDialogOpen] = useState(false)
  const [tagToEdit, setTagToEdit] = useState<TagTreeNode | null>(null)
  const [editTagMode, setEditTagMode] = useState<EditTagMode>('all')
  const [editTagName, setEditTagName] = useState('')
  const [editTagAliases, setEditTagAliases] = useState<string[]>([])
  const [editTagParentId, setEditTagParentId] = useState<number | null>(null)
  const [isSavingTagEdit, setIsSavingTagEdit] = useState(false)
  const [isDeleteDialogOpen, setIsDeleteDialogOpen] = useState(false)
  const [tagToDelete, setTagToDelete] = useState<TagTreeNode | null>(null)
  const [deletingTagIds, setDeletingTagIds] = useState<Record<number, boolean>>({})
  const [isSelfPasswordDialogOpen, setIsSelfPasswordDialogOpen] = useState(false)
  const [selfPasswordOld, setSelfPasswordOld] = useState('')
  const [selfPasswordNext, setSelfPasswordNext] = useState('')
  const [selfPasswordError, setSelfPasswordError] = useState('')
  const [isSavingSelfPassword, setIsSavingSelfPassword] = useState(false)
  const [isResetPasswordDialogOpen, setIsResetPasswordDialogOpen] = useState(false)
  const [resetPasswordUsername, setResetPasswordUsername] = useState('')
  const [resetPasswordNext, setResetPasswordNext] = useState('')
  const [resetPasswordError, setResetPasswordError] = useState('')
  const [isResettingPassword, setIsResettingPassword] = useState(false)
  const [isRegisterDialogOpen, setIsRegisterDialogOpen] = useState(false)
  const [registerUsername, setRegisterUsername] = useState('')
  const [registerPassword, setRegisterPassword] = useState('')
  const [registerError, setRegisterError] = useState('')
  const [isRegistering, setIsRegistering] = useState(false)
  const [isUpdateRoleDialogOpen, setIsUpdateRoleDialogOpen] = useState(false)
  const [isCredentialsDialogOpen, setIsCredentialsDialogOpen] = useState(false)
  const [updateRoleUsername, setUpdateRoleUsername] = useState('')
  const [updateRoleValue, setUpdateRoleValue] = useState('3')
  const [updateRoleError, setUpdateRoleError] = useState('')
  const [isUpdatingRole, setIsUpdatingRole] = useState(false)

  const canRegisterUser = Boolean(currentUser?.allowed_actions?.includes('register_user'))
  const canUpdateUserRole = Boolean(currentUser?.allowed_actions?.includes('update_user_role'))
  const isAdminUser = canRegisterUser || canUpdateUserRole

  const tagNameMap = useMemo(() => {
    const map = new Map<string, string>()
    const walk = (nodes: TagTreeNode[]) => {
      nodes.forEach((node) => {
        map.set(String(node.id), node.name)
        if (node.children?.length) walk(node.children)
      })
    }
    walk(tagTree)
    return map
  }, [tagTree])

  const tagParentMap = useMemo(() => {
    const map = new Map<number, number | null>()
    const walk = (nodes: TagTreeNode[], parentId: number | null) => {
      nodes.forEach((node) => {
        map.set(node.id, parentId)
        if (node.children?.length) walk(node.children, node.id)
      })
    }
    walk(tagTree, null)
    return map
  }, [tagTree])

  const pictures = usePicturesSection({
    activeKey,
    pathname,
    currentUser,
    onNavigate,
    tagOptions
  })
  const tagWorkspace = useTagWorkspace({
    activeKey,
    pathname,
    tagTree,
    onNavigate
  })

  const importEagleTaskDetail = useMemo(() => {
    if (!taskDetail || !['import_eagle', 'eagle_import'].includes(taskDetail.kind ?? '')) return null
    return {
      params: (taskDetail.params ?? {}) as ImportEagleParams,
      result: (taskDetail.result ?? null) as ImportEagleResult | null
    }
  }, [taskDetail])

  const reimportUnsupportedTaskDetail = useMemo(() => {
    if (!taskDetail || taskDetail.kind !== 'reimport_unsupported') return null
    return {
      params: (taskDetail.params ?? {}) as ReimportUnsupportedParams,
      result: (taskDetail.result ?? null) as ReimportUnsupportedResult | null
    }
  }, [taskDetail])

  const parentSelectOptions = useMemo(
    () => [{ key: 'root', label: '无父级' }, ...tagOptions],
    [tagOptions]
  )

  const collectTagSubtreeIds = useCallback((node: TagTreeNode): number[] => {
    const ids: number[] = [node.id]
    if (node.children?.length) {
      node.children.forEach((child) => {
        ids.push(...collectTagSubtreeIds(child))
      })
    }
    return ids
  }, [])

  const applyTagFilter = useCallback((node: TagTreeNode) => {
    const ids = Array.from(new Set(collectTagSubtreeIds(node))).map(String)
    const savedListUrl = window.sessionStorage.getItem('picfolio:lastPicturesListUrl') ?? ''
    let savedListSearch = ''
    if (savedListUrl) {
      try {
        savedListSearch = new URL(savedListUrl, window.location.origin).search
      } catch {
        savedListSearch = ''
      }
    }
    const currentFilters = parseFiltersFromSearch(window.location.search || savedListSearch)
    const nextFilters = replacePictureTagFilter(currentFilters, ids)
    pictures.setFilters(nextFilters)
    onNavigate(`/pictures${buildFilterSearch(nextFilters)}`)
  }, [collectTagSubtreeIds, onNavigate, pictures])

  const handleLogout = () => {
    onLogout()
  }

  const fetchTasks = useCallback(async () => {
    setIsLoadingTasks(true)
    setTasksError('')
    const options = {
      // Job API 返回 JSON，即使代理未正确声明 Content-Type 也按 JSON 解析。
      expect: 'json' as const,
      onUnauthorized: () => onNavigate('/login'),
      onError: (message: string) => setTasksError(message || '获取任务失败。')
    }
    const [background, oneOff] = await Promise.all([
      request<JobListResponse>('/api/jobs?category=background&page=1&page_size=100', options),
      request<JobListResponse>('/api/jobs?category=one_off&page=1&page_size=50', options)
    ])
    setIsLoadingTasks(false)
    if (!background || !oneOff) return
    if (!Array.isArray(background.items) || !Array.isArray(oneOff.items)) {
      setTasksError('任务数据格式不正确。')
      return
    }
    const items = Array.from(new Map([...background.items, ...oneOff.items].map((task) => [task.id, task])).values())
    setTasks(items)
    setTaskDetail((prev) => {
      if (!prev?.id) return prev
      const nextTask = items.find((task) => task.id === prev.id)
      return nextTask ?? prev
    })
  }, [onNavigate])

  const openTaskDetail = useCallback(async (task: TaskInfo) => {
    if (!task.id) return
    setTaskDetail(task)
    const result = await request<TaskInfo>(`/api/jobs/${task.id}`, {
      onUnauthorized: () => onNavigate('/login')
    })
    if (!result) return
    setTaskDetail((current) => current?.id === task.id ? result : current)
  }, [onNavigate])

  const fetchSystemVersion = useCallback(async () => {
    setIsLoadingSystemVersion(true)
    setSystemVersionError('')
    const result = await request<string>('/api/system/version', {
      expect: 'auto',
      onUnauthorized: () => onNavigate('/login'),
      onError: (message) => {
        setSystemVersionError(message || '获取版本号失败。')
      }
    })
    setIsLoadingSystemVersion(false)
    if (!result || typeof result !== 'string') return
    const trimmed = result.trim()
    if (!trimmed) {
      setSystemVersionError('版本号格式不正确。')
      return
    }
    setSystemVersion(trimmed)
  }, [onNavigate])

  const fetchTags = useCallback(async () => {
    if (!currentUser) return
    setIsLoadingTags(true)
    try {
      const data = await request<TagTreeNode[]>('/api/tag/list', {
        onUnauthorized: () => onNavigate('/login'),
        onError: () => {
          setTagOptions([])
          setTagTree([])
        }
      })
      if (!data) {
        setTagOptions([])
        setTagTree([])
        return
      }
      const safeData = Array.isArray(data) ? data : []
      setTagTree(safeData)
      setTagOptions(toTagOptions(safeData))
    } finally {
      setIsLoadingTags(false)
    }
  }, [currentUser, onNavigate])

  useEffect(() => {
    if (currentUser === null) {
      onNavigate('/login')
    }
  }, [currentUser, onNavigate])

  useEffect(() => {
    if (!currentUser || !leafMenuKeys.length) return
    if (pathname === '/' || !leafMenuKeys.includes(activeKey)) {
      onNavigate(`/${defaultMenuKey}`)
    }
  }, [pathname, currentUser, onNavigate, leafMenuKeys, activeKey, defaultMenuKey])

  useEffect(() => {
    setIsNavDrawerOpen(false)
  }, [pathname])

  useEffect(() => {
    if (activeKey !== 'settings') return
    void fetchTasks()
    void fetchSystemVersion()
  }, [activeKey, fetchTasks, fetchSystemVersion])

  useEffect(() => {
    if (activeKey !== 'settings') return
    const hasActiveJobs = tasks.some((task) =>
      ['queued', 'running', 'retrying', 'cancel_requested'].includes((task.status ?? '').toLowerCase())
    )
    if (!hasActiveJobs) return
    const timer = window.setInterval(() => {
      void fetchTasks()
    }, JOB_POLL_INTERVAL_MS)
    return () => window.clearInterval(timer)
  }, [activeKey, fetchTasks, tasks])

  useEffect(() => {
    if (!currentUser || (activeKey !== 'pictures' && activeKey !== 'tags' && activeKey !== 'intakes' && activeKey !== 'channels')) return
    void fetchTags()
  }, [currentUser, activeKey, fetchTags])

  const openImportDialog = () => {
    setIsImportDialogOpen(true)
    setImportError('')
    setImportCheckResult(null)
  }

  const closeImportDialog = () => {
    if (isCheckingImport || isRunningImport) return
    setIsImportDialogOpen(false)
    setImportError('')
  }

  const openReimportDialog = () => {
    setIsReimportDialogOpen(true)
    setReimportError('')
  }

  const closeReimportDialog = () => {
    if (isRunningReimport) return
    setIsReimportDialogOpen(false)
    setReimportError('')
  }

  const openThumbnailRefreshDialog = () => {
    setThumbnailRefreshError('')
    setIsThumbnailRefreshDialogOpen(true)
  }

  const closeThumbnailRefreshDialog = () => {
    if (isRunningThumbnailRefresh) return
    setIsThumbnailRefreshDialogOpen(false)
    setThumbnailRefreshError('')
  }

  const runImportCheck = async () => {
    const rootDir = importRootDir.trim()
    const prefix = importFolderPrefix.trim()
    if (!rootDir) {
      setImportError('请输入 root_dir。')
      return
    }
    if (!prefix) {
      setImportError('请输入 folder_prefix。')
      return
    }
    setImportError('')
    setIsCheckingImport(true)
    const result = await request<ImportCheckResult>('/api/import/eagle/check', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        root_dir: rootDir,
        folder_prefix: prefix,
        skip_tag_import: skipTagImport
      }),
      onUnauthorized: () => onNavigate('/login')
    })
    setIsCheckingImport(false)
    if (!result) return
    if (typeof result !== 'object' || result === null || typeof result.items_total !== 'number' || typeof result.tag_total !== 'number') {
      setImportError('检查结果格式不正确。')
      return
    }
    setImportCheckResult(result)
    toast('导入检查完成。', { type: 'success' })
  }

  const runImportExecute = async () => {
    const rootDir = importRootDir.trim()
    const prefix = importFolderPrefix.trim()
    if (!rootDir) {
      setImportError('请输入 root_dir。')
      return
    }
    if (!prefix) {
      setImportError('请输入 folder_prefix。')
      return
    }
    setImportError('')
    setIsRunningImport(true)
    const result = await request<{ job_id?: string; status?: string }>('/api/import/eagle', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        root_dir: rootDir,
        folder_prefix: prefix,
        skip_tag_import: skipTagImport
      }),
      onUnauthorized: () => onNavigate('/login')
    })
    setIsRunningImport(false)
    if (!result) return
    const jobId = result?.job_id ?? ''
    toast(jobId ? `已提交导入任务：${jobId}` : '已提交导入任务。', { type: 'success' })
    setIsImportDialogOpen(false)
    void fetchTasks()
  }

  const runReimportExecute = async () => {
    const year = reimportYear.trim()
    const month = reimportMonth.trim()
    const day = reimportDay.trim()
    if (!year) {
      setReimportError('请输入 year。')
      return
    }
    if (!/^\d{1,6}$/.test(year)) {
      setReimportError('year 必须是正整数。')
      return
    }
    if (day && !month) {
      setReimportError('填写 day 时必须同时填写 month。')
      return
    }
    if (month && !/^\d{1,2}$/.test(month)) {
      setReimportError('month 必须是 1-12 的整数。')
      return
    }
    if (day && !/^\d{1,2}$/.test(day)) {
      setReimportError('day 必须是 1-31 的整数。')
      return
    }

    const body: Record<string, number> = { year: Number(year) }
    if (month) body.month = Number(month)
    if (day) body.day = Number(day)

    setReimportError('')
    setIsRunningReimport(true)
    const result = await request<{ job_id?: string; status?: string }>('/api/import/unsupported', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
      onUnauthorized: () => onNavigate('/login')
    })
    setIsRunningReimport(false)
    if (!result) return
    const jobId = result?.job_id ?? ''
    toast(jobId ? `已提交重导任务：${jobId}` : '已提交重导任务。', { type: 'success' })
    setIsReimportDialogOpen(false)
    void fetchTasks()
  }

  const runThumbnailRefreshExecute = async () => {
    const startItemId = thumbnailRefreshStartItemId.trim()
    const endItemId = thumbnailRefreshEndItemId.trim()
    const createdAtStart = thumbnailRefreshCreatedAtStart.trim()
    const createdAtEnd = thumbnailRefreshCreatedAtEnd.trim()
    const idPattern = /^[1-9]\d*$/

    if (startItemId && !idPattern.test(startItemId)) {
      setThumbnailRefreshError('起始 ID 必须是正整数。')
      return
    }
    if (endItemId && !idPattern.test(endItemId)) {
      setThumbnailRefreshError('结束 ID 必须是正整数。')
      return
    }
    if (startItemId && endItemId && Number(startItemId) > Number(endItemId)) {
      setThumbnailRefreshError('起始 ID 不能大于结束 ID。')
      return
    }

    const createdAtStartSeconds = createdAtStart ? toDayBoundaryUnixSeconds(createdAtStart, 'start') : ''
    const createdAtEndSeconds = createdAtEnd ? toDayBoundaryUnixSeconds(createdAtEnd, 'end') : ''
    if ((createdAtStart && !createdAtStartSeconds) || (createdAtEnd && !createdAtEndSeconds)) {
      setThumbnailRefreshError('创建时间格式不正确。')
      return
    }
    if (createdAtStartSeconds && createdAtEndSeconds && Number(createdAtStartSeconds) > Number(createdAtEndSeconds)) {
      setThumbnailRefreshError('创建时间起点不能晚于终点。')
      return
    }

    const body: Record<string, number> = {}
    if (startItemId) body.start_item_id = Number(startItemId)
    if (endItemId) body.end_item_id = Number(endItemId)
    if (createdAtStartSeconds) body.created_at_start = Number(createdAtStartSeconds)
    if (createdAtEndSeconds) body.created_at_end = Number(createdAtEndSeconds)

    setThumbnailRefreshError('')
    setIsRunningThumbnailRefresh(true)
    const result = await request<{ job_id?: string; status?: string }>('/api/snapshots/refresh', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
      onUnauthorized: () => onNavigate('/login')
    })
    setIsRunningThumbnailRefresh(false)
    if (!result) return
    const jobId = result.job_id ?? ''
    toast(jobId ? `已提交重刷缩略图任务：${jobId}` : '已提交重刷缩略图任务。', { type: 'success' })
    setIsThumbnailRefreshDialogOpen(false)
    void fetchTasks()
  }

  const handleTaskAction = async (jobId: string, action: 'cancel' | 'delete' | 'retry' | 'run-now' | 'pause' | 'resume') => {
    setTaskActionLoading((prev) => ({ ...prev, [jobId]: true }))
    const actionPath = action === 'delete' ? '' : `/${action}`
    const result = await request(`/api/jobs/${jobId}${actionPath}`, {
      method: action === 'delete' ? 'DELETE' : 'POST',
      onUnauthorized: () => onNavigate('/login'),
      expect: 'none'
    })
    setTaskActionLoading((prev) => ({ ...prev, [jobId]: false }))
    if (!result) return
    toast(
      action === 'cancel'
        ? '已请求取消任务。'
        : action === 'retry'
          ? '已重新排队任务。'
          : action === 'run-now'
            ? '已安排任务立即执行。'
            : action === 'pause'
              ? '已暂停后续调度；正在执行的批次结束后生效。'
              : action === 'resume'
                ? '已恢复任务调度。'
                : '已清理任务记录。',
      { type: 'success' }
    )
    if (action === 'delete') {
      setTaskDetail((current) => current?.id === jobId ? null : current)
    }
    void fetchTasks()
  }

  const openSelfPasswordDialog = () => {
    setSelfPasswordOld('')
    setSelfPasswordNext('')
    setSelfPasswordError('')
    setIsSelfPasswordDialogOpen(true)
  }

  const closeSelfPasswordDialog = () => {
    if (isSavingSelfPassword) return
    setIsSelfPasswordDialogOpen(false)
    setSelfPasswordError('')
  }

  const handleChangeSelfPassword = async () => {
    if (!selfPasswordOld.trim()) {
      setSelfPasswordError('请输入旧密码。')
      return
    }
    if (!selfPasswordNext.trim()) {
      setSelfPasswordError('请输入新密码。')
      return
    }

    setSelfPasswordError('')
    setIsSavingSelfPassword(true)
    try {
      const result = await request('/api/user/password', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          old_password: selfPasswordOld,
          new_password: selfPasswordNext.trim()
        }),
        expect: 'none',
        onUnauthorized: () => onNavigate('/login'),
        onError: (message) => {
          setSelfPasswordError(message || '修改密码失败。')
        }
      })

      if (!result) return
      toast('密码已更新。', { type: 'success' })
      setIsSelfPasswordDialogOpen(false)
    } finally {
      setIsSavingSelfPassword(false)
    }
  }

  const openResetPasswordDialog = () => {
    setResetPasswordUsername('')
    setResetPasswordNext('')
    setResetPasswordError('')
    setIsResetPasswordDialogOpen(true)
  }

  const closeResetPasswordDialog = () => {
    if (isResettingPassword) return
    setIsResetPasswordDialogOpen(false)
    setResetPasswordError('')
  }

  const handleResetPassword = async () => {
    if (!isAdminUser) return
    const trimmedUsername = resetPasswordUsername.trim()
    if (!trimmedUsername) {
      setResetPasswordError('请输入用户名。')
      return
    }
    if (!resetPasswordNext.trim()) {
      setResetPasswordError('请输入新密码。')
      return
    }

    setResetPasswordError('')
    setIsResettingPassword(true)
    try {
      const result = await request('/api/user/password', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          username: trimmedUsername,
          new_password: resetPasswordNext.trim()
        }),
        expect: 'none',
        onUnauthorized: () => onNavigate('/login'),
        onError: (message) => {
          setResetPasswordError(message || '重置密码失败。')
        }
      })

      if (!result) return
      toast('密码已重置。', { type: 'success' })
      setIsResetPasswordDialogOpen(false)
    } finally {
      setIsResettingPassword(false)
    }
  }

  const openRegisterDialog = () => {
    setRegisterUsername('')
    setRegisterPassword('')
    setRegisterError('')
    setIsRegisterDialogOpen(true)
  }

  const closeRegisterDialog = () => {
    if (isRegistering) return
    setIsRegisterDialogOpen(false)
    setRegisterError('')
  }

  const handleRegisterUser = async () => {
    if (!canRegisterUser) return
    const trimmedUsername = registerUsername.trim()
    if (!trimmedUsername) {
      setRegisterError('请输入用户名。')
      return
    }
    if (!registerPassword.trim()) {
      setRegisterError('请输入密码。')
      return
    }

    setRegisterError('')
    setIsRegistering(true)
    try {
      const result = await request('/api/user/register', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          username: trimmedUsername,
          password: registerPassword
        }),
        expect: 'none',
        onUnauthorized: () => onNavigate('/login'),
        onError: (message) => {
          setRegisterError(message || '注册失败。')
        }
      })

      if (!result) return
      toast('用户已创建。', { type: 'success' })
      setIsRegisterDialogOpen(false)
    } finally {
      setIsRegistering(false)
    }
  }

  const openUpdateRoleDialog = () => {
    setUpdateRoleUsername('')
    setUpdateRoleValue('3')
    setUpdateRoleError('')
    setIsUpdateRoleDialogOpen(true)
  }

  const closeUpdateRoleDialog = () => {
    if (isUpdatingRole) return
    setIsUpdateRoleDialogOpen(false)
    setUpdateRoleError('')
  }

  const handleUpdateRole = async () => {
    if (!canUpdateUserRole) return
    const trimmedUsername = updateRoleUsername.trim()
    if (!trimmedUsername) {
      setUpdateRoleError('请输入用户名。')
      return
    }
    if (!updateRoleValue) {
      setUpdateRoleError('请选择角色。')
      return
    }

    setUpdateRoleError('')
    setIsUpdatingRole(true)
    try {
      const result = await request('/api/user/role', {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          username: trimmedUsername,
          role: Number(updateRoleValue)
        }),
        expect: 'none',
        onUnauthorized: () => onNavigate('/login'),
        onError: (message) => {
          setUpdateRoleError(message || '修改身份失败。')
        }
      })

      if (!result) return
      toast('用户身份已更新。', { type: 'success' })
      setIsUpdateRoleDialogOpen(false)
    } finally {
      setIsUpdatingRole(false)
    }
  }

  const openAddTagDialog = (parentId: number | null = null, lockParent = false) => {
    setTagFormName('')
    setTagFormAliases([])
    setTagFormParentId(parentId)
    setIsTagParentLocked(lockParent)
    setIsTagDialogOpen(true)
  }

  const closeAddTagDialog = () => {
    if (isAddingTag) return
    setIsTagDialogOpen(false)
    setIsTagParentLocked(false)
  }

  const openDeleteTagDialog = (tag: TagTreeNode) => {
    setTagToDelete(tag)
    setIsDeleteDialogOpen(true)
  }

  const openEditTagDialog = (tag: TagTreeNode, mode: EditTagMode = 'all') => {
    setTagToEdit(tag)
    setEditTagMode(mode)
    setEditTagName(tag.name)
    setEditTagAliases(tag.aliases ?? [])
    setEditTagParentId(tag.parent_id ?? tagParentMap.get(tag.id) ?? null)
    setIsEditTagDialogOpen(true)
  }

  const openDetailTagEdit = (tagId: number, mode: 'name' | 'parent' | 'aliases') => {
    const path = findTagPath(tagTree, tagId)
    const tag = path[path.length - 1]
    if (tag) openEditTagDialog(tag, mode)
  }

  const closeEditTagDialog = () => {
    if (isSavingTagEdit) return
    setIsEditTagDialogOpen(false)
    setTagToEdit(null)
    setEditTagName('')
    setEditTagParentId(null)
  }

  const closeDeleteTagDialog = () => {
    if (tagToDelete && deletingTagIds[tagToDelete.id]) return
    setIsDeleteDialogOpen(false)
    setTagToDelete(null)
  }

  const handleAddTag = async () => {
    if (!currentUser) return
    const trimmed = tagFormName.trim()
    if (!trimmed) {
      toast('Tag name is required.', { type: 'warning' })
      return
    }

    const aliases = Array.from(new Set(tagFormAliases.map((alias) => alias.trim()).filter(Boolean)))
    if (aliases.length > 100 || aliases.some((alias) => Array.from(alias).length > 200)) {
      toast('最多 100 个别名，每个最多 200 字。', { type: 'warning' })
      return
    }
    setIsAddingTag(true)
    try {
      const result = await request('/api/tag/add', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          name: trimmed,
          parent_id: tagFormParentId,
          aliases
        }),
        onUnauthorized: () => onNavigate('/login'),
        onError: (message) => toast(message, { type: 'error' }),
        expect: 'none'
      })

      if (!result) return

      setTagFormName('')
      setTagFormAliases([])
      setTagFormParentId(null)
      setIsTagDialogOpen(false)
      await fetchTags()
    } finally {
      setIsAddingTag(false)
    }
  }

  const handleDeleteTag = async (tagId: number): Promise<boolean> => {
    if (!currentUser) return false
    setDeletingTagIds((prev) => ({ ...prev, [tagId]: true }))
    try {
      const result = await request(`/api/tag/delete/${tagId}`, {
        method: 'POST',
        onUnauthorized: () => onNavigate('/login'),
        onError: (message) => toast(message, { type: 'error' }),
        expect: 'none'
      })
      if (!result) return false
      toast('Tag deleted.', { type: 'success' })
      await fetchTags()
      return true
    } finally {
      setDeletingTagIds((prev) => {
        const next = { ...prev }
        delete next[tagId]
        return next
      })
    }
  }

  const handleEditTag = async () => {
    if (!currentUser || !tagToEdit) return
    const trimmed = editTagName.trim()
    if (!trimmed) {
      toast('Tag name is required.', { type: 'warning' })
      return
    }

    const aliases = Array.from(new Set(editTagAliases.map((alias) => alias.trim()).filter(Boolean)))
    if (aliases.length > 100 || aliases.some((alias) => Array.from(alias).length > 200)) {
      toast('最多 100 个别名，每个最多 200 字。', { type: 'warning' })
      return
    }
    const expected = { name: tagToEdit.name, parent_id: tagToEdit.parent_id ?? null, aliases: tagToEdit.aliases ?? [] }
    const definition = {
      name: editTagMode !== 'parent' ? trimmed : expected.name,
      parent_id: editTagMode === 'all' || editTagMode === 'parent' ? editTagParentId : expected.parent_id,
      aliases: editTagMode === 'all' || editTagMode === 'aliases' ? aliases : expected.aliases
    }
    if (JSON.stringify(definition) === JSON.stringify(expected)) { closeEditTagDialog(); return }
    setIsSavingTagEdit(true)
    try {
      const saved = await request(`/api/tag/${tagToEdit.id}`, {
        method: 'PUT', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ ...definition, expected }),
        onUnauthorized: () => onNavigate('/login'), expect: 'none'
      })
      if (!saved) return
      toast('Tag updated.', { type: 'success' })
      setIsEditTagDialogOpen(false)
      setTagToEdit(null)
      setEditTagName('')
      setEditTagParentId(null)
      await fetchTags()
      if (pictures.selectedItemId !== null) await pictures.fetchItemTags(pictures.selectedItemId)
    } finally {
      setIsSavingTagEdit(false)
    }
  }

  return (
    <PageHeaderActionsContext.Provider value={pageHeaderActionsHost}>
    <main data-nav-open={isRailExpanded || undefined} className={`home ${pictures.selectedItemId !== null ? 'home--detail' : ''}`}>
      <nav className="home__quick-nav" aria-label="快捷导航"
        onKeyDown={(event) => {
          if (event.key === 'Escape' && isRailExpanded) {
            event.stopPropagation()
            setIsRailExpanded(false)
          }
        }}>
        <button type="button" aria-expanded={isRailExpanded} aria-label={isRailExpanded ? '收起页面导航' : '展开页面导航'}
          onClick={() => setIsRailExpanded((prev) => !prev)}>
          <span className="home__menu-toggle-icon" aria-hidden="true">☰</span>
        </button>
        {navItems.map((item) => {
          const links = item.children?.length ? item.children : [item]
          return links.map((link, index) => {
            const label = link === item ? item.label : `${item.label} · ${link.label}`
            const icon = index === 0 ? item.icon : link.icon
            return icon ? <button key={link.key} type="button" data-user={item.key === 'me' || undefined} aria-label={label} title={label}
              aria-current={link.key === activeNavKey ? 'page' : undefined}
              onClick={() => selectNavItem(link.key)}>{icon}<span className="home__quick-label">{label}</span></button> : null
          })
        })}
      </nav>
      {activeKey !== 'pictures' ? (
        <header className="home__header">
          <div className="home__header-left">
            <button
              type="button"
              className="home__menu-toggle"
              onClick={() => setIsNavDrawerOpen((prev) => !prev)}
              aria-expanded={isNavDrawerOpen}
              aria-controls="home-nav-drawer"
              aria-label={isNavDrawerOpen ? '关闭页面导航' : '打开页面导航'}
            >
              <span className="home__menu-toggle-icon" aria-hidden="true">☰</span>
            </button>
            <Logo />
            <div className="home__brand">
              <strong className="home__brand-title">{pageHeader.title}</strong>
            </div>
          </div>
          <div className={`home__page-toolbar ${activeKey === 'intakes' || activeKey === 'channels' ? 'home__page-toolbar--intakes' : ''}`} ref={setPageHeaderActionsHost} aria-label={`${pageHeader.title}工具栏`} />
        </header>
      ) : null}

      <button
        type="button"
        className="home__nav-backdrop"
        data-open={isNavDrawerOpen || undefined}
        disabled={!isNavDrawerOpen}
        aria-label="关闭导航"
        onClick={() => setIsNavDrawerOpen(false)}
      />

      <aside id="home-nav-drawer" className={`home__nav-drawer ${isNavDrawerOpen ? 'home__nav-drawer--open' : ''}`.trim()}>
        <div className="home__nav-drawer-header">
          <strong className="home__nav-drawer-title">页面导航</strong>
          <button type="button" className="home__nav-drawer-close" onClick={() => setIsNavDrawerOpen(false)}>
            ✕
          </button>
        </div>
        <div className="home__nav-drawer-body">
          <NavMenu items={navItems} activeKey={activeNavKey} onSelect={selectNavItem} />
        </div>
      </aside>

      {activeKey === 'me' ? (
        <section className="home__content home__content--page">
          <UserSection
            onCurrentUserChange={onLoginSuccess}
            currentUser={currentUser}
            isAdminUser={isAdminUser}
            canRegisterUser={canRegisterUser}
            canUpdateUserRole={canUpdateUserRole}
            onLogout={handleLogout}
            openSelfPasswordDialog={openSelfPasswordDialog}
            openResetPasswordDialog={openResetPasswordDialog}
            openUpdateRoleDialog={openUpdateRoleDialog}
            openRegisterDialog={openRegisterDialog}
            isSelfPasswordDialogOpen={isSelfPasswordDialogOpen}
            closeSelfPasswordDialog={closeSelfPasswordDialog}
            isSavingSelfPassword={isSavingSelfPassword}
            selfPasswordOld={selfPasswordOld}
            setSelfPasswordOld={setSelfPasswordOld}
            selfPasswordNext={selfPasswordNext}
            setSelfPasswordNext={setSelfPasswordNext}
            selfPasswordError={selfPasswordError}
            handleChangeSelfPassword={handleChangeSelfPassword}
            isResetPasswordDialogOpen={isResetPasswordDialogOpen}
            closeResetPasswordDialog={closeResetPasswordDialog}
            isResettingPassword={isResettingPassword}
            resetPasswordUsername={resetPasswordUsername}
            setResetPasswordUsername={setResetPasswordUsername}
            resetPasswordNext={resetPasswordNext}
            setResetPasswordNext={setResetPasswordNext}
            resetPasswordError={resetPasswordError}
            handleResetPassword={handleResetPassword}
            isUpdateRoleDialogOpen={isUpdateRoleDialogOpen}
            closeUpdateRoleDialog={closeUpdateRoleDialog}
            isUpdatingRole={isUpdatingRole}
            updateRoleUsername={updateRoleUsername}
            setUpdateRoleUsername={setUpdateRoleUsername}
            updateRoleValue={updateRoleValue}
            setUpdateRoleValue={setUpdateRoleValue}
            updateRoleError={updateRoleError}
            handleUpdateRole={handleUpdateRole}
            roleOptions={roleOptions}
            isRegisterDialogOpen={isRegisterDialogOpen}
            closeRegisterDialog={closeRegisterDialog}
            isRegistering={isRegistering}
            registerUsername={registerUsername}
            setRegisterUsername={setRegisterUsername}
            registerPassword={registerPassword}
            setRegisterPassword={setRegisterPassword}
            registerError={registerError}
            handleRegisterUser={handleRegisterUser}
          />
        </section>
      ) : activeKey === 'pictures' ? (
        <PicturesSection
          onNavigate={onNavigate}
          onToggleNavDrawer={() => setIsNavDrawerOpen((prev) => !prev)}
          tagNameMap={tagNameMap}
          onTagsChange={fetchTags}
          canCreateTags={['ADMIN', 'MANAGER', 'USER'].includes(currentUser?.role ?? '')}
          tagOptions={tagOptions}
          isLoadingTags={isLoadingTags}
          itemListWidthMin={pictures.ITEM_LIST_WIDTH_MIN}
          itemListWidthMax={pictures.ITEM_LIST_WIDTH_MAX}
          handleCreateTagFromPictures={() => pictures.handleCreateItemTag(fetchTags)}
          {...pictures}
          canManageDetailTags={tagTree.length > 0 && ['ADMIN', 'MANAGER', 'USER'].includes(currentUser?.role ?? '')}
          onEditDetailTag={openDetailTagEdit}
          isTagDefinitionEditOpen={isEditTagDialogOpen}
        />
      ) : activeKey === 'tags' ? (
        <section className="home__content home__content--page">
          <TagsSection
            canManageTags={['ADMIN', 'MANAGER', 'USER'].includes(currentUser?.role ?? '')}
            onNavigate={onNavigate}
            isLoadingTags={isLoadingTags}
            tagTree={tagTree}
            levelPath={tagWorkspace.levelPath}
            missingLevel={tagWorkspace.missingLevel}
            onBrowseTag={tagWorkspace.browseTag}
            searchKeyword={tagWorkspace.searchKeyword}
            setSearchKeyword={tagWorkspace.setSearchKeyword}
            openAddTagDialog={openAddTagDialog}
            fetchTags={fetchTags}
            applyTagFilter={applyTagFilter}
            openEditTagDialog={openEditTagDialog}
            openDeleteTagDialog={openDeleteTagDialog}
            isTagDialogOpen={isTagDialogOpen}
            closeAddTagDialog={closeAddTagDialog}
            isAddingTag={isAddingTag}
            handleAddTag={handleAddTag}
            tagFormAliases={tagFormAliases}
            setTagFormAliases={setTagFormAliases}
            tagFormName={tagFormName}
            setTagFormName={setTagFormName}
            parentSelectOptions={parentSelectOptions}
            tagFormParentId={tagFormParentId}
            isTagParentLocked={isTagParentLocked}
            setTagFormParentId={setTagFormParentId}
            isDeleteDialogOpen={isDeleteDialogOpen}
            tagToDelete={tagToDelete}
            deletingTagIds={deletingTagIds}
            closeDeleteTagDialog={closeDeleteTagDialog}
            handleDeleteTag={handleDeleteTag}
            setIsDeleteDialogOpen={setIsDeleteDialogOpen}
            setTagToDelete={setTagToDelete}
          />
        </section>
      ) : activeKey === 'settings' ? (
        <section className="home__content home__content--page">
          <SettingsSection
            isLoadingSystemVersion={isLoadingSystemVersion}
            systemVersionError={systemVersionError}
            systemVersion={systemVersion}
            openImportDialog={openImportDialog}
            openReimportDialog={openReimportDialog}
            openThumbnailRefreshDialog={openThumbnailRefreshDialog}
            canManageCredentials={currentUser?.role === 'ADMIN'}
            openCredentials={() => setIsCredentialsDialogOpen(true)}
            isLoadingTasks={isLoadingTasks}
            fetchTasks={fetchTasks}
            tasksError={tasksError}
            tasks={tasks}
            taskActionLoading={taskActionLoading}
            handleTaskAction={handleTaskAction}
            taskDetail={taskDetail}
            setTaskDetail={setTaskDetail}
            openTaskDetail={openTaskDetail}
            importEagleTaskDetail={importEagleTaskDetail}
            reimportUnsupportedTaskDetail={reimportUnsupportedTaskDetail}
            isReimportDialogOpen={isReimportDialogOpen}
            closeReimportDialog={closeReimportDialog}
            isRunningReimport={isRunningReimport}
            runReimportExecute={runReimportExecute}
            reimportYear={reimportYear}
            setReimportYear={setReimportYear}
            reimportMonth={reimportMonth}
            setReimportMonth={setReimportMonth}
            reimportDay={reimportDay}
            setReimportDay={setReimportDay}
            reimportError={reimportError}
            isThumbnailRefreshDialogOpen={isThumbnailRefreshDialogOpen}
            closeThumbnailRefreshDialog={closeThumbnailRefreshDialog}
            isRunningThumbnailRefresh={isRunningThumbnailRefresh}
            runThumbnailRefreshExecute={runThumbnailRefreshExecute}
            thumbnailRefreshStartItemId={thumbnailRefreshStartItemId}
            setThumbnailRefreshStartItemId={setThumbnailRefreshStartItemId}
            thumbnailRefreshEndItemId={thumbnailRefreshEndItemId}
            setThumbnailRefreshEndItemId={setThumbnailRefreshEndItemId}
            thumbnailRefreshCreatedAtStart={thumbnailRefreshCreatedAtStart}
            setThumbnailRefreshCreatedAtStart={setThumbnailRefreshCreatedAtStart}
            thumbnailRefreshCreatedAtEnd={thumbnailRefreshCreatedAtEnd}
            setThumbnailRefreshCreatedAtEnd={setThumbnailRefreshCreatedAtEnd}
            thumbnailRefreshError={thumbnailRefreshError}
            isImportDialogOpen={isImportDialogOpen}
            closeImportDialog={closeImportDialog}
            isCheckingImport={isCheckingImport}
            isRunningImport={isRunningImport}
            runImportCheck={runImportCheck}
            runImportExecute={runImportExecute}
            importRootDir={importRootDir}
            setImportRootDir={setImportRootDir}
            importFolderPrefix={importFolderPrefix}
            setImportFolderPrefix={setImportFolderPrefix}
            skipTagImport={skipTagImport}
            setSkipTagImport={setSkipTagImport}
            importError={importError}
            importCheckResult={importCheckResult}
          />
          <CredentialsDialog
            open={isCredentialsDialogOpen}
            onClose={() => setIsCredentialsDialogOpen(false)}
            onUnauthorized={() => onNavigate('/login')}
          />
        </section>
      ) : activeKey === 'intakes' ? (
        <section className="home__content home__content--page">
          <IntakesSection onNavigate={onNavigate} tagTree={tagTree} onTagsChange={fetchTags} view={intakeView} />
        </section>
      ) : activeKey === 'channels' ? (
        <section className="home__content home__content--page">
          {currentUser?.allowed_actions?.includes('manage_channels') && <ChannelsSection onNavigate={onNavigate} tagTree={tagTree} view={channelView} onChangeView={view => navigateView('channels', view)} />}
        </section>
      ) : activeKey === 'similar' ? (
        <section className="home__content home__content--page">
          <SimilarSection key={pathname} onPicturesChanged={pictures.refreshAfterImageMerge} reference={Number(pathname.split('/')[2]) || undefined} manage={!!currentUser?.allowed_actions?.includes('manage_similarity')} onNavigate={onNavigate} />
        </section>
      ) : activeKey === 'trash' ? (
        <section className="home__content home__content--page">
          <TrashSection onNavigate={onNavigate} />
        </section>
      ) : (
        <section className="home__content">
          <section className="home__panel home__panel--empty">
            <p className="home__empty">This section is not available yet.</p>
          </section>
        </section>
      )}
      <EditTagDialog
        open={isEditTagDialogOpen}
        mode={editTagMode}
        tag={tagToEdit}
        saving={isSavingTagEdit}
        aliases={editTagAliases}
        onAliasesChange={setEditTagAliases}
        name={editTagName}
        onNameChange={setEditTagName}
        parentId={editTagParentId}
        onParentChange={setEditTagParentId}
        parentOptions={parentSelectOptions}
        excludedParentIds={tagToEdit ? collectTagSubtreeIds(tagToEdit) : []}
        onClose={closeEditTagDialog}
        onSave={() => void handleEditTag()}
      />
    </main>
    </PageHeaderActionsContext.Provider>
  )
}

export default HomePage
