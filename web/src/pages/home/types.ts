import type { CurrentUser } from '../../App'

export type ItemSummary = {
  id: number
  name: string
  created_at: string
  updated_at?: string
  diff_cover_id?: number | null
  source_url?: Array<{ url: string } | string>
  width: number
  height: number
  duration?: number | null
  file_type: string | number
  file_path: string
  file_size?: number
  creator?: number
  hash?: string
  allowed_actions?: string[]
}

export type ItemDetail = ItemSummary & {
  diff_items?: ItemSummary[]
}

export type DeletedItem = {
  item: ItemSummary
  deleted_at: number
  deleted_by?: number | null
}

export type ItemTag = {
  id: number
  name: string
  allowed_actions?: string[]
  aliases?: string[]
}

export type TaskInfo = {
  id?: string
  kind?: string
  category?: 'background' | 'one_off'
  paused?: boolean
  status?: string
  trigger_type?: string
  params?: Record<string, unknown> | null
  execution_config?: Record<string, unknown> | null
  checkpoint?: Record<string, unknown> | null
  result?: Record<string, unknown> | null
  error?: string | null
  progress?: number | string | TaskProgress
  retry_count?: number
  created_at?: number
  started_at?: number | null
  finished_at?: number | null
  scheduled_at?: number | null
  heartbeat_at?: number | null
}

export type JobListResponse = {
  items: TaskInfo[]
  page: number
  page_size: number
  total: number
}

export type IntakeTask = {
  history_hidden: boolean
  blocked_reason?:string|null
  author_name?: string | null
  id: number
  provider: string
  source_key: string
  source_url: string
  origin_key: string | null
  fetched_at?: number | null
  source_published_at: number | null
  metadata: { title?: string; author_key?: string; tags?: string[] }
  media_count: number | null
  media: IntakeMedia[]
  review_decision: 'approved' | 'rejected' | null
  import_options: { selected_media_indexes?: number[]; group_mode?: 'diff' | 'none'; selected_tag_ids?: number[] }
  status: string
  attempt_count: number
  next_retry_at: number | null
  error: string | null
  created_at: number
  updated_at: number
}

export type IntakeMedia = {
  media_index: number
  status: string
  staging_path: string | null
  mime_type: string | null
  selected: boolean | null
  item_id: number | null
  error: string | null
}

export type IntakePage = {
  items: IntakeTask[]
  page: number
  page_size: number
  total: number
}

export type PixivArtistWatch = {
  artist_id: string
  artist_name: string | null
  backfill_count: number | null
  initial_scan_complete: boolean
  enabled: boolean
  last_scan_attempt_at: number | null
  last_successful_scan_at: number | null
  next_scan_at: number | null
  failure_count: number
  last_discovered_count: number
  error: string | null
  intake_count: number
}

export type TaskProgress = {
  current?: number
  total?: number
  message?: string | null
}

export type ImportEagleParams = {
  root_dir?: string
  folder_prefix?: string
  skip_tag_import?: boolean
  action?: string
}

export type ImportEagleTagImportResult = {
  created?: number
  existing?: number
  reactivated?: number
  input_duplicates?: number
  skipped_empty?: number
  folder_nodes?: number
  tag_groups?: number
}

export type ImportEagleResult = {
  items_imported?: number
  item_failed?: number
  items_skipped_deleted?: number
  items_missing_metadata?: number
  items_missing_file?: number
  tag_missing?: number
  tag_bind_failed?: number
  tag_import?: ImportEagleTagImportResult | null
  errors?: string[]
}

export type CrawlerCheckpoint = {
 next_run_at?:number;last_discovered?:number;last_processed?:number;discovered_total?:number;processed_total?:number;
 provider_backoff?:Record<string,{retry_at:number;error_code:string}>
}

export type SnapshotRefreshCheckpoint = {
  last_item_id?: number
  processed?: number
  total?: number
  failures?: Array<{ item_id?: number; attempts?: number; error?: string; abandoned?: boolean }>
}

export type ThumbnailRefreshParams = {
  start_item_id?: number
  end_item_id?: number
  created_at_start?: number
  created_at_end?: number
  upper_item_id?: number
}

export type ThumbnailRefreshCheckpoint = {
  last_item_id?: number
  processed?: number
  total?: number
  refreshed?: number
  failures?: Array<{ item_id?: number; attempts?: number; error?: string }>
}

export type ThumbnailRefreshResult = {
  total?: number
  refreshed?: number
}

export type ReimportUnsupportedParams = {
  year?: number
  month?: number
  day?: number
  action?: string
}

export type ReimportUnsupportedResult = {
  scanned?: number
  reimported?: number
  errors?: string[]
}

export type ImportCheckResult = {
  items_total: number
  items_skipped_deleted: number
  items_missing_metadata: number
  items_missing_file: number
  tag_total: number
  folder_nodes: number
  tag_groups: number
}

export type ItemFilters = {
  order: string
  tagIds: string[]
  startTime: string
  endTime: string
}

export type TagTreeNode = {
  id: number
  name: string
  aliases?: string[]
  parent_id?: number | null
  children?: TagTreeNode[]
}

export type TagWorkspaceSummary = {
  totalCount: number
  rootCount: number
  maxDepth: number
}

export type HomePageProps = {
  onNavigate: (path: string, options?: { replace?: boolean }) => void
  pathname: string
  currentUser: CurrentUser | null | undefined
  onLoginSuccess: (nextUser: CurrentUser) => void
  onLogout: () => void
}
