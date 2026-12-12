export type Page<T> = { items: T[]; total: number; page: number; page_size: number; queued_sends?: number }
export type Channel = { id: number; provider: string; external_bot_id: string; name: string; owner_user_id: number; enabled: boolean; config: { admin_user_ids: string[] }; state: { username: string; health: string; error?: string | null }; version: number; credentials_configured: boolean }
export type Room = { id: number; channel_id: number; kind: string; external_id: string; sub_id: string; name: string; enabled: boolean; state: { verified: boolean; health: string; error?: string | null }; version: number }
export type TagCondition = { tag_ids: number[]; include_descendants: boolean; thumbnail_ready?: boolean }
export type Condition = { steps: TagCondition[] }
export const normalizeCondition = (condition: Condition): Condition => Array.isArray(condition?.steps)
  ? condition
  : { steps: [{ tag_ids: [], include_descendants: false }] }
export type Subscription = { id: number; room_id: number; name: string; enabled: boolean; triggers: string[]; condition: Condition; template: string; media_mode: string; version: number; revision: number; invalid_reason?: string | null }
export type Execution = { id: string; kind: string; status: string; display_status?: string; archived?: boolean; version: number; created_at: number; next_attempt_at: number | null; error: string | null; retry_count: number; target: { channel_id: number; room_id?: number; subscription_id?: number; item_id?: number; sender_user_id?: string; sender_name?: string; chat_id?: string; thread_id?: string; text?: string }; consumers: Array<{ key: string; status: string; attempt_count: number; last_error_code?: string; result: unknown; progress: { index?: number; parts?: Array<{ method: string; state: string; message_id?: string; message_ids?: string[]; media?: Array<{ id: number; hash: string }> }> } | null }>; allowed_operations: string[] }
export type View = 'connections' | 'rooms' | 'subscriptions' | 'events'
export type Entity = Channel | Room | Subscription
export type Draft = { id?: number; version?: number; name: string; enabled: boolean; token: string; admins: string; channel_id: string; room_id: string; kind: string; external_id: string; sub_id: string; triggers: string[]; condition: Condition; template: string; media_mode: string }
export const blankDraft = (): Draft => ({ name: '', enabled: true, token: '', admins: '', channel_id: '', room_id: '', kind: 'group', external_id: '', sub_id: '', triggers: ['item_tags_changed', 'items_imported_created'], condition: { steps: [] }, template: '{{name}}\n标签：{{tags}}\n来源：{{source_urls}}', media_mode: 'original' })
export const viewLabels: Record<View, string> = { connections: '渠道', rooms: '频道', subscriptions: '推送订阅', events: '执行记录' }
export const statusLabel: Record<string, string> = { pending: '等待执行', processing: '执行中', retrying: '等待继续/重试', waiting: '等待处理', succeeded: '成功', skipped: '已跳过', failed: '失败', ready: '正常', unchecked: '待检查', error: '异常', verified: '已验证', topic_unverified: '话题待验证', blocked: '不可用', sent: '最近发送成功', partial: '部分已发送', unknown: '可能已送达', confirmed: '平台已确认', sending: '发送结果待确认' }
export const errorLabel: Record<string,string> = { not_authorized: '不是本 Bot 的管理员', verification_failed: '地址或发送权限验证未通过，请重新检查', bot_removed: 'Bot 已离开或被移出目标频道', auth_error: 'Token 失效，请更新并检查连接', forbidden: '没有目标频道发送权限', webhook_conflict: '已有 Webhook，需要显式接管接收', receiver_conflict: '存在其他接收程序', room_unverified: '请验证频道或明确发送测试', credentials_unavailable: '凭据不可用，请检查加密密钥', unknown: '可能已发送，请明确处理结果', expired: '超过有效期', condition_changed: '图片已不满足订阅条件', subscription_changed: '订阅配置或目标已变化', channel_disabled: '渠道已停用', room_disabled: '频道已停用', bot_busy: '等待 Bot', send_pacing: '排队等待发送', rate_limited: 'Telegram 限流，等待重试', invalid_target_or_message: '地址或消息不符合平台要求', media_unavailable: '媒体文件不可用', media_unsupported: '图片无法以当前模式发送，请检查或使用原图文件', storage_error: '保存执行证据失败，请检查数据库', cancelled: '已取消' }
export const subscriptionBody = (draft: Draft) => ({ room_id: Number(draft.room_id), name: draft.name, enabled: draft.enabled, triggers: draft.triggers, condition: draft.condition, template: draft.template, media_mode: draft.media_mode, expected_version: draft.version ?? null })

export const splitAdminIds = (text: string): string[] => [...new Set(text.split(/[\s,，]+/).filter(Boolean))]

// Single-select controls return a string; tolerate arrays left by an older form.
export const singleSelection = (value: string | string[]): string => Array.isArray(value) ? (value[value.length - 1] ?? '') : value
