import Loading from '../../component/loading'
import EmptyState from '../../component/empty-state'
import { useEffect, useMemo, useState } from 'react'
import type { CurrentUser } from '../../App'
import InputField from '../../component/input-field'
import Button from '../../component/button'
import NavMenu from '../../component/nav-menu'
import NavigationIcon from '../home/sections/NavigationIcon'
import type { NavMenuItem } from '../../component/nav-menu'
import SelectField from '../../component/select-field'
import type { SelectFieldOption, SelectFieldValue } from '../../component/select-field'
import Radio from '../../component/radio'
import Checkbox from '../../component/checkbox'
import Switch from '../../component/switch'
import Pagination from '../../component/pagination'
import Tag from '../../component/tag'
import TimePicker from '../../component/time-picker'
import Dialog from '../../component/dialog'
import type { DialogSize } from '../../component/dialog'
import toast from '../../utils/toast'
import ImageViewer from '../../component/image-viewer'
import Slider from '../../component/slider'
import ProgressBar from '../../component/progress-bar'
import { useContextMenu } from '../../component/context-menu'
import './style.css'

type ComponentsShowcasePageProps = {
  onNavigate: (path: string) => void
  pathname: string
  currentUser: CurrentUser | null | undefined
  onLoginSuccess: (nextUser: CurrentUser) => void
  onLogout: () => void
}

const menuItems: NavMenuItem[] = [
  {
    key: 'interaction',
    label: '输入',
    children: [
      { key: 'input', label: 'Input' },
      { key: 'button', label: 'Button' },
      { key: 'radio', label: 'Radio' },
      { key: 'checkbox', label: 'Checkbox' },
      { key: 'switch', label: 'Switch' },
      { key: 'pagination', label: 'Pagination' },
      { key: 'select', label: 'Select' },
      { key: 'slider', label: 'Slider' },
      { key: 'time', label: 'TimePicker' }
    ]
  },
  {
    key: 'display',
    label: '展示',
    children: [
      { key: 'tag', label: 'Tag' },
      { key: 'empty-state', label: 'EmptyState' },
      { key: 'loading', label: 'Loading' },
      { key: 'progress', label: 'ProgressBar' },
      { key: 'image-viewer', label: 'ImageViewer' },
      { key: 'context-menu', label: 'ContextMenu' },
      { key: 'toast', label: 'Toast' },
      { key: 'dialog', label: 'Dialog' },
      { key: 'nav', label: 'NavMenu' }
    ]
  }
]

const navDemoItems: NavMenuItem[] = [
  {
    key: 'docs',
    label: 'Docs',
    icon: <NavigationIcon name="events" />,
    children: [
      { key: 'docs-getting-started', label: 'Getting Started', icon: <NavigationIcon name="pending" /> },
      { key: 'docs-api', label: 'API' }
    ]
  },
  {
    key: 'guides',
    label: 'Guides',
    children: [
      { key: 'guides-styling', label: 'Styling' },
      { key: 'guides-routing', label: 'Routing' }
    ]
  }
]

const selectDemoOptions: SelectFieldOption[] = [
  {
    key: 'frontend',
    label: 'Frontend',
    children: [
      { key: 'frontend-react', label: 'React' },
      { key: 'frontend-vue', label: 'Vue' },
      {
        key: 'frontend-tooling',
        label: 'Tooling',
        children: [
          { key: 'frontend-tooling-vite', label: 'Vite' },
          { key: 'frontend-tooling-webpack', label: 'Webpack' }
        ]
      }
    ]
  },
  {
    key: 'backend',
    label: 'Backend',
    children: [
      { key: 'backend-nodejs', label: 'Node.js' },
      { key: 'backend-go', label: 'Go' }
    ]
  },
  { key: 'design', label: 'Design' }
]

const MenuDownloadIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="M8 2.5v7" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
    <path d="m5.25 7.75 2.75 2.75 2.75-2.75" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
    <path d="M3.5 12.5h9" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
  </svg>
)

const MenuDetailIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="M3.5 3.5h9v9h-9z" stroke="currentColor" strokeWidth="1.25" />
    <path d="M5.5 6h5M5.5 8h5M5.5 10h3" stroke="currentColor" strokeWidth="1.25" strokeLinecap="round" />
  </svg>
)

const MenuEditIcon = () => (
  <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path d="M3.5 12.5h3l6-6-3-3-6 6v3Z" stroke="currentColor" strokeWidth="1.25" strokeLinejoin="round" />
    <path d="m8.5 4 3 3" stroke="currentColor" strokeWidth="1.25" strokeLinecap="round" />
  </svg>
)

const sectionKeys = new Set(['loading', 'empty-state', 'input', 'button', 'radio', 'checkbox', 'switch', 'pagination', 'select', 'slider', 'time', 'dialog', 'toast', 'tag', 'nav', 'image-viewer', 'progress', 'context-menu'])

const getMenuKeyFromPath = (pathname: string): string => {
  if (!pathname.startsWith('/components')) return 'input'
  const parts = pathname.split('/').filter(Boolean)
  const segment = parts[1]
  if (!segment) return 'input'
  return sectionKeys.has(segment) ? segment : 'input'
}

const ComponentsShowcasePage = ({ onNavigate, pathname }: ComponentsShowcasePageProps) => {
  const { openMenu } = useContextMenu()
  const [menuKey, setMenuKey] = useState(() => getMenuKeyFromPath(pathname))
  const [navDemoKey, setNavDemoKey] = useState('docs-getting-started')
  const [selectedOptionKeys, setSelectedOptionKeys] = useState<string[]>(['frontend', 'frontend-react', 'frontend-vue', 'backend-nodejs', 'design'])
  const [createdOptions, setCreatedOptions] = useState<SelectFieldOption[]>([])
  const [selectedLockedOptionKeys, setSelectedLockedOptionKeys] = useState<string[]>(['frontend-react'])
  const [selectedSingleOptionKey, setSelectedSingleOptionKey] = useState<string>('design')
  const [selectedSingleLockedOptionKey, setSelectedSingleLockedOptionKey] = useState<string>('design')
  const [loadingDemo, setLoadingDemo] = useState(true)
  const [switchDemo, setSwitchDemo] = useState(true)
  const [paginationPage, setPaginationPage] = useState(24)
  const [checkedDemo, setCheckedDemo] = useState(false)
  const [selectedRadio, setSelectedRadio] = useState('all')
  const [tagValues, setTagValues] = useState<string[]>(['React', 'TypeScript', 'Vite'])
  const [value, setValue] = useState('')
  const [rate, setRate] = useState('')
  const [pickedDate, setPickedDate] = useState('2026-03-07')
  const [pickedDateTime, setPickedDateTime] = useState('2026-03-07 09:30')
  const [pickedTime, setPickedTime] = useState('16:45')
  const [dialogSize, setDialogSize] = useState<DialogSize>('md')
  const [dialogOrigin, setDialogOrigin] = useState<DOMRect>()
  const [dialogOpen, setDialogOpen] = useState(false)
  const [nestedDialogOpen, setNestedDialogOpen] = useState(false)
  const [dangerDialogOpen, setDangerDialogOpen] = useState(false)
  const [volume, setVolume] = useState(38)
  const [brightness, setBrightness] = useState(72)
  const [progressValue, setProgressValue] = useState(64)
  const demoImageUrl = '/api/item/detail/1'

  const sections = useMemo(
    () => ({
      loading: {
        title: 'Loading',
        content: <div className="demo__stack"><Button variant="neutral" onClick={() => setLoadingDemo((value) => !value)}>{loadingDemo ? '隐藏加载状态' : '显示加载状态'}</Button>{loadingDemo ? <><Loading variant="skeleton" message="正在加载图片" /><Loading message="正在加载更多图片" /><Loading variant="centered" message="正在加载详情" /></> : null}</div>
      },
      'empty-state': {
        title: 'EmptyState',
        content: <div className="demo__stack"><EmptyState kind="collection" message="暂无待确认内容" /><EmptyState compact kind="tasks" message="暂无手动任务" /><EmptyState kind="channels" message="还没有连接渠道" action={<Button onClick={() => toast('新增渠道')}>新增渠道</Button>} /></div>
      },
      pagination: {
        title: 'Pagination',
        content: <Pagination page={paginationPage} totalPages={60} onPageChange={setPaginationPage} />
      },
      input: {
        title: 'Input',
        content: (
          <div className="demo__stack demo__stack--lg">
            <InputField
              status="normal"
              placeholder="Type something..."
              value={value}
              onChange={(event) => setValue(event.target.value)}
            />
            <InputField
              status="normal"
              placeholder="0"
              value={rate}
              onChange={(event) => setRate(event.target.value)}
              leftText="Rate"
              rightText="%"
              validator={(next) => {
                if (next.trim() === '') return 'Rate is required'
                const num = Number(next)
                if (Number.isNaN(num)) return 'Rate must be a number'
                if (num < 0 || num > 100) return 'Rate must be between 0 and 100'
                return true
              }}
            />
            <InputField status="disabled" value="Disabled content" />
            <InputField readOnly value="Read only content" />
            <InputField status="error" placeholder="Invalid value" />
          </div>
        )
      },
      button: {
        title: 'Button',
        content: (
          <div className="demo__stack">
            <div className="demo__buttons">
              <Button variant="primary">Primary</Button>
              <Button variant="neutral">Neutral</Button>
              <Button variant="success">展开</Button>
              <Button variant="danger">Danger</Button>
            </div>
            <div className="demo__buttons">
              <Button status="normal">Normal</Button>
              <Button status="normal" disabled onClick={() => toast('不应触发')}>Disabled + normal</Button>
              <Button status="loading">Loading</Button>
              <Button status="disabled">Disabled</Button>
            </div>
          </div>
        )
      },
      switch: {
        title: 'Switch',
        content: <div className="demo__stack">
          <p className="demo__hint">用于开启或关闭选项，支持文字点击、Tab 聚焦和空格切换，滑块随状态平滑移动。</p>
          <Switch checked={switchDemo} onChange={setSwitchDemo} label="创建差分组" />
          <div className="demo__nav-state">当前状态：{switchDemo ? '已开启' : '已关闭'}</div>
          <div className="demo__buttons">
            <Switch checked={false} onChange={() => {}} disabled label="禁用关闭" />
            <Switch checked onChange={() => {}} disabled label="禁用开启" />
            <Switch checked={switchDemo} onChange={setSwitchDemo} aria-label="仅图标开关" />
          </div>
        </div>
      },
      checkbox: {
        title: 'Checkbox',
        content: <div className="demo__stack">
          <p className="demo__hint">圆形复选框，支持点击、Tab 聚焦和空格切换；选中时绘制勾号，取消时收回。</p>
          <Checkbox checked={checkedDemo} onChange={setCheckedDemo} label="导入这张图片" />
          <div className="demo__nav-state">当前状态：{checkedDemo ? '已选择' : '未选择'}</div>
          <div className="demo__buttons">
            <Checkbox checked={checkedDemo} indeterminate={!checkedDemo} onChange={setCheckedDemo} label="部分选中 / 全选" />
            <Checkbox checked={false} onChange={() => {}} disabled label="禁用未选中" />
            <Checkbox checked onChange={() => {}} disabled label="禁用已选中" />
            <Checkbox checked={checkedDemo} onChange={setCheckedDemo} aria-label="仅图标复选框" />
          </div>
        </div>
      },
      radio: {
        title: 'Radio',
        content: (
          <div className="demo__stack demo__stack--lg">
            <p className="demo__hint">用于少量且互斥的选项；使用胶囊分段样式，支持点击与方向键切换。</p>
            <Radio
              options={[
                { key: 'all', label: '所有' },
                { key: 'unread', label: '未读来电' }
              ]}
              value={selectedRadio}
              onChange={setSelectedRadio}
              ariaLabel="来电筛选"
            />
            <div className="demo__nav-state">当前选择：{selectedRadio}</div>
            <Radio
              options={[
                { key: 'masonry', label: '瀑布流' },
                { key: 'rows', label: '水平排布' }
              ]}
              value="masonry"
              onChange={() => {}}
              ariaLabel="禁用的展示方式"
              disabled
            />
          </div>
        )
      },
      select: {
        title: 'Select',
        content: (
          <div className="demo__stack">
            <p className="demo__hint">支持搜索、多选与单选，已选项完整换行展示，点击 × 或聚焦叉号后按 Enter / 空格可移除；锁定项不可移除。输入新名称可新建并选中（仅当前演示）；父项可一键选中所有子项。</p>
            <SelectField
              options={[...selectDemoOptions, ...createdOptions]}
              onCreate={async (name) => {
                const key = `demo-${Date.now()}`
                setCreatedOptions((prev) => [...prev, { key, label: name }])
                return key
              }}
              value={selectedOptionKeys}
              onChange={(next: SelectFieldValue) => setSelectedOptionKeys(Array.isArray(next) ? next : next ? [next] : [])}
              mode="multiple"
              placeholder="Select skills (multiple)"
            />
            <div className="demo__nav-state">Selected keys: {selectedOptionKeys.join(', ') || '(none)'}</div>
            <SelectField
              fitOptions
              options={selectDemoOptions}
              value={selectedLockedOptionKeys}
              onChange={(next: SelectFieldValue) => setSelectedLockedOptionKeys(Array.isArray(next) ? next : next ? [next] : [])}
              mode="multiple"
              forcedSelectedKeys={['design']}
              forcedUnselectedKeys={['backend-go', 'frontend-tooling-webpack']}
              placeholder="Select skills (with locked rules)"
            />
            <div className="demo__nav-state">Locked: design always selected; backend-go / frontend-tooling-webpack always unselected.</div>
            <div className="demo__nav-state">Selected keys (locked demo): {selectedLockedOptionKeys.join(', ') || '(none)'}</div>
            <SelectField
              options={selectDemoOptions}
              value={selectedSingleOptionKey}
              onChange={(next: SelectFieldValue) => setSelectedSingleOptionKey(Array.isArray(next) ? (next[0] ?? '') : next)}
              mode="single"
              placeholder="Select one skill"
            />
            <div className="demo__nav-state">Selected key (single): {selectedSingleOptionKey || '(none)'}</div>
            <SelectField
              options={selectDemoOptions}
              value={selectedSingleLockedOptionKey}
              onChange={(next: SelectFieldValue) => setSelectedSingleLockedOptionKey(Array.isArray(next) ? (next[0] ?? '') : next)}
              mode="single"
              forcedUnselectedKeys={['backend-go', 'frontend-tooling-webpack']}
              placeholder="Select one skill (with locked unselectable options)"
            />
            <div className="demo__nav-state">Locked in single: backend-go / frontend-tooling-webpack cannot be selected.</div>
            <div className="demo__nav-state">Selected key (single locked demo): {selectedSingleLockedOptionKey || '(none)'}</div>
            <SelectField
              options={selectDemoOptions}
              value={['frontend-react', 'design']}
              onChange={() => {}}
              mode="multiple"
              placeholder="Disabled select"
              disabled
            />
            <SelectField
              options={selectDemoOptions}
              value="backend-go"
              onChange={() => {}}
              mode="single"
              placeholder="Disabled single select"
              disabled
            />
          </div>
        )
      },
      slider: {
        title: 'Slider',
        content: (
          <div className="demo__stack demo__stack--lg">
            <p className="demo__hint">支持最小/最大值、步进与禁用/错误状态。</p>
            <Slider value={volume} onChange={setVolume} min={0} max={100} step={1} leftText="Volume" rightText="%" />
            <div className="demo__nav-state">Volume: {volume}%</div>
            <Slider
              value={brightness}
              onChange={setBrightness}
              min={0}
              max={100}
              step={5}
              leftText="Brightness"
              rightText="%"
              formatValue={(val) => `${val}`}
            />
            <Slider value={45} onChange={() => {}} leftText="Disabled" rightText="%" status="disabled" />
            <Slider value={20} onChange={() => {}} leftText="Error" rightText="%" status="error" />
          </div>
        )
      },
      time: {
        title: 'TimePicker',
        content: (
          <div className="demo__stack demo__stack--lg">
            <p className="demo__hint">支持 date / datetime / time 三种模式，使用自定义面板，不使用浏览器原生日期选择器。</p>
            <TimePicker
              mode="date"
              value={pickedDate}
              onChange={setPickedDate}
              leftText="Date"
              rightText="Pick"
            />
            <div className="demo__nav-state">Date: {pickedDate || '(none)'}</div>
            <TimePicker
              mode="datetime"
              value={pickedDateTime}
              onChange={setPickedDateTime}
              leftText="DateTime"
              rightText="Pick"
            />
            <div className="demo__nav-state">DateTime: {pickedDateTime || '(none)'}</div>
            <TimePicker
              mode="time"
              value={pickedTime}
              onChange={setPickedTime}
              leftText="Time"
              rightText="Pick"
            />
            <div className="demo__nav-state">Time: {pickedTime || '(none)'}</div>
            <TimePicker mode="date" value="" onChange={() => {}} status="disabled" leftText="Disabled" rightText="Pick" />
          </div>
        )
      },
      dialog: {
        title: 'Dialog',
        content: (
          <div className="demo__stack">
            <p className="demo__hint">支持标题、描述与自定义内容区域，可配置按钮与关闭行为。</p>
            <div className="demo__buttons">
              <Button variant="primary" onClick={(event) => { setDialogOrigin(event.currentTarget.getBoundingClientRect()); setDialogSize('md'); setDialogOpen(true) }}>
                Open Dialog
              </Button>
              <Button variant="neutral" onClick={() => { setDialogOrigin(undefined); setDialogSize('xl'); setDialogOpen(true) }}>
                打开宽屏对话框
              </Button>
              <Button variant="danger" onClick={() => setDangerDialogOpen(true)}>
                Open Danger Dialog
              </Button>
            </div>
            <Dialog
              open={dialogOpen}
              motionOrigin={dialogOrigin}
              size={dialogSize}
              title="Invite collaborators"
              description="Send the invite link to teammates. You can revoke access anytime from the project settings."
              onClose={() => setDialogOpen(false)}
              actions={[
                { key: 'cancel', label: 'Cancel', variant: 'neutral', onClick: () => setDialogOpen(false) },
                { key: 'confirm', label: 'Send Invite', variant: 'primary', onClick: () => setDialogOpen(false) }
              ]}
            >
              <div className="demo__stack">
                <InputField leftText="名称" value={value} onChange={(event) => setValue(event.target.value)} />
                <SelectField options={selectDemoOptions} mode="multiple" value={selectedOptionKeys}
                  onChange={(next) => setSelectedOptionKeys(Array.isArray(next) ? next : next ? [next] : [])} placeholder="弹窗内标签" />
                <TimePicker mode="date" value={pickedDate} onChange={setPickedDate} leftText="日期" />
                <Button variant="neutral" onClick={() => setNestedDialogOpen(true)}>打开内层弹窗</Button>
                <Dialog open={nestedDialogOpen} title="内层弹窗" onClose={() => setNestedDialogOpen(false)}>
                  <InputField leftText="内层输入" value={rate} onChange={(event) => setRate(event.target.value)} />
                </Dialog>
              </div>
            </Dialog>
            <Dialog
              open={dangerDialogOpen}
              title="Delete environment"
              description="This will permanently remove the environment and all deployments attached to it."
              onClose={() => setDangerDialogOpen(false)}
              size="sm"
              actions={[
                { key: 'cancel', label: 'Keep Environment', variant: 'neutral', onClick: () => setDangerDialogOpen(false) },
                { key: 'delete', label: 'Delete', variant: 'danger', onClick: () => setDangerDialogOpen(false) }
              ]}
            />
          </div>
        )
      },
      tag: {
        title: 'Tag',
        content: (
          <div className="demo__stack">
            <p className="demo__hint">视觉风格参考 Select 多选后的标签效果，支持普通与可移除模式。</p>
            <div className="demo__tags">
              <Tag>React</Tag>
              <Tag>TypeScript</Tag>
              <Tag>Vite</Tag>
              <Tag variant="neutral">Neutral</Tag>
            </div>
            <div className="demo__tags">
              {tagValues.map((tag) => (
                <Tag
                  key={tag}
                  removable
                  onRemove={() => setTagValues((prev) => prev.filter((item) => item !== tag))}
                >
                  {tag}
                </Tag>
              ))}
              <Tag variant="neutral" removable disabled>
                Disabled
              </Tag>
            </div>
            <div className="demo__nav-state">Remaining tags: {tagValues.join(', ') || '(none)'}</div>
          </div>
        )
      },
      progress: {
        title: 'ProgressBar',
        content: (
          <div className="demo__stack demo__stack--lg">
            <p className="demo__hint">适用于展示任务进度或系统状态。</p>
            <ProgressBar value={progressValue} max={100} label="Syncing assets" />
            <div className="demo__buttons">
              <Button variant="neutral" onClick={() => setProgressValue((prev) => Math.max(prev - 10, 0))}>
                -10%
              </Button>
              <Button variant="primary" onClick={() => setProgressValue((prev) => Math.min(prev + 10, 100))}>
                +10%
              </Button>
            </div>
            <ProgressBar value={100} max={100} status="success" label="Upload complete" />
            <ProgressBar value={68} max={100} status="warning" label="Running checks" />
            <ProgressBar value={32} max={100} status="error" label="Retrying sync" />
            <ProgressBar value={40} max={100} status="normal" size="sm" label="Small size" />
            <ProgressBar value={40} max={100} status="normal" size="lg" label="Large size" />
          </div>
        )
      },
      toast: {
        title: 'Toast',
        content: (
          <div className="demo__stack">
            <p className="demo__hint">提示框在右侧显示，支持关闭，展示时长会随文案长度自动调整。</p>
            <div className="demo__buttons">
              <Button
                variant="primary"
                onClick={() => {
                  toast('Saved. Your changes are now live.', { type: 'success' })
                }}
              >
                Show Short Toast
              </Button>
              <Button
                variant="neutral"
                onClick={() => {
                  toast(
                    'We are syncing the latest metrics to your dashboard. This might take a few seconds depending on data volume.',
                    { type: 'info' }
                  )
                }}
              >
                Show Long Toast
              </Button>
              <Button
                variant="neutral"
                onClick={() => {
                  toast('This action needs your attention before proceeding.', { type: 'warning' })
                }}
              >
                Show Warning Toast
              </Button>
              <Button
                variant="danger"
                onClick={() => {
                  toast('Upload failed. Please check your connection and try again.', { type: 'error' })
                }}
              >
                Show Error Toast
              </Button>
            </div>
          </div>
        )
      },
      'image-viewer': {
        title: 'ImageViewer',
        content: (
          <div className="demo__stack demo__stack--lg">
            <p className="demo__hint">支持缩放、拖动与一键恢复默认视图。</p>
            <div className="demo__image-frame">
              <ImageViewer src={demoImageUrl} alt="Demo item 1" />
            </div>
          </div>
        )
      },
      'context-menu': {
        title: 'ContextMenu',
        content: (
          <div className="demo__stack demo__stack--lg">
            <p className="demo__hint">在下方任一区域右键。高频操作位于顶部，普通行保留图标、快捷键提示槽位，并支持悬停或聚焦展开多级子菜单。</p>
            <Button variant="neutral" aria-haspopup="menu" onClick={event => openMenu(event, { anchorToTarget: true, items: [{ key: 'first', label: '选项一', onClick: () => toast('已选择选项一') }, { key: 'second', label: '选项二', onClick: () => toast('已选择选项二') }] })}>打开按钮浮窗</Button>
            <div className="demo__context-grid">
              {[
                { key: 'picture-1024', label: 'Picture 1024', tone: 'blue' as const },
                { key: 'picture-2048', label: 'Picture 2048', tone: 'amber' as const },
                { key: 'picture-4096', label: 'Picture 4096', tone: 'emerald' as const }
              ].map((item) => (
                <button
                  key={item.key}
                  type="button"
                  className={`demo__context-card demo__context-card--${item.tone}`}
                  onContextMenu={(event) => {
                    openMenu(event, {
                      data: item,
                      items: [
                        {
                          key: 'open',
                          label: `打开 ${item.label}`,
                          icon: <MenuDetailIcon />,
                          presentation: 'quick',
                          onClick: () => toast(`Open ${item.label}`, { type: 'info' })
                        },
                        {
                          key: 'copy-id',
                          label: `复制 ID: ${item.key}`,
                          icon: <MenuDownloadIcon />,
                          presentation: 'quick',
                          onClick: () => toast(`Copied ${item.key}`, { type: 'success' })
                        },
                        { key: 'sep-1', type: 'separator' },
                        {
                          key: 'archive',
                          label: '归档',
                          icon: <MenuEditIcon />,
                          shortcut: '⌘ ⇧ A',
                          disabled: item.key === 'picture-4096',
                          onClick: () => toast(`Archived ${item.label}`, { type: 'success' })
                        },
                        {
                          key: 'export',
                          label: '导出为',
                          icon: <MenuDownloadIcon />,
                          children: [
                            {
                              key: 'png',
                              label: 'PNG 图像',
                              shortcut: '⌘ ⇧ P',
                              onClick: () => toast(`Exported ${item.label} as PNG`, { type: 'success' })
                            },
                            {
                              key: 'other-formats',
                              label: '其他格式',
                              children: [
                                {
                                  key: 'jpeg',
                                  label: 'JPEG 图像',
                                  onClick: () => toast(`Exported ${item.label} as JPEG`, { type: 'success' })
                                },
                                {
                                  key: 'webp',
                                  label: 'WebP 图像',
                                  onClick: () => toast(`Exported ${item.label} as WebP`, { type: 'success' })
                                }
                              ]
                            }
                          ]
                        },
                        {
                          key: 'delete',
                          label: '删除',
                          icon: <MenuDetailIcon />,
                          danger: true,
                          onClick: () => toast(`Deleted ${item.label}`, { type: 'warning' })
                        }
                      ]
                    })
                  }}
                >
                  <span className="demo__context-card-title">{item.label}</span>
                  <span className="demo__context-card-meta">Right click for actions</span>
                </button>
              ))}
            </div>
            <div className="demo__nav-state">快捷键仅由 <code>shortcut</code> 字段展示，本组件不注册全局快捷键；建议在图片卡片、标签树节点、任务列表行等局部区域挂 onContextMenu，而不是全局屏蔽整个页面。</div>
          </div>
        )
      },
      nav: {
        title: 'NavMenu',
        content: (
          <div className="demo__stack">
            <p className="demo__hint">点击分组展开，再点击子项触发 onSelect。</p>
            <div className="demo__nav-preview">
              <div className="demo__nav-panel">
                <NavMenu items={navDemoItems} activeKey={navDemoKey} onSelect={setNavDemoKey} />
              </div>
              <div className="demo__nav-state">Current key: {navDemoKey}</div>
            </div>
          </div>
        )
      }
    }),
    [
      navDemoKey,
      loadingDemo,
      pickedDate,
      pickedDateTime,
      pickedTime,
      brightness,
      progressValue,
      rate,
      selectedLockedOptionKeys,
      selectedOptionKeys,
      selectedRadio,
      checkedDemo,
      switchDemo,
      paginationPage,
      selectedSingleLockedOptionKey,
      selectedSingleOptionKey,
      tagValues,
      value,
      volume,
      dialogOpen,
      dialogOrigin,
      nestedDialogOpen,
      dialogSize,
      dangerDialogOpen
    ]
  )

  const currentSection = sections[menuKey as keyof typeof sections] ?? sections.input

  useEffect(() => {
    setMenuKey(getMenuKeyFromPath(pathname))
  }, [pathname])

  return (
    <main className="demo">
      <header className="demo__header">
        <h1 className="demo__title">Components Showcase</h1>
        <a
          href="/"
          className="demo__back"
          onClick={(event) => {
            event.preventDefault()
            onNavigate('/')
          }}
        >
          Back Home
        </a>
      </header>

      <div className="demo__layout">
        <aside className="demo__aside">
          <p className="demo__aside-title">Menu</p>
          <NavMenu
            items={menuItems}
            activeKey={menuKey}
            onSelect={(key) => {
              setMenuKey(key)
              onNavigate(`/components/${key}`)
            }}
          />
        </aside>

        <section className="demo__content">
          <p className="demo__label">{currentSection.title}</p>
          {currentSection.content}
        </section>
      </div>
    </main>
  )
}

export default ComponentsShowcasePage
