import EmptyState from '../../../component/empty-state'
import {useState} from 'react'
import CredentialSyncDialog from './CredentialSyncDialog'
import type {ExternalCredential} from '../hooks/useCredentialManager'
import Button from '../../../component/button'
import Checkbox from '../../../component/checkbox'
import Dialog from '../../../component/dialog'
import InputField from '../../../component/input-field'
import SelectField from '../../../component/select-field'
import useCredentialManager from '../hooks/useCredentialManager'
import './CredentialsDialog.css'

type Props = { open: boolean; onClose: () => void; onUnauthorized: () => void }
const platformName = (provider: string) => provider === 'pixiv' ? 'Pixiv' : provider
const formatTime = (timestamp: number) => new Date(timestamp * 1000).toLocaleString()

export default function CredentialsDialog({ open, onClose, onUnauthorized }: Props) {
  const [syncTarget,setSyncTarget]=useState<ExternalCredential|null>(null)
  const manager = useCredentialManager(open, onUnauthorized)
  const { form, busy } = manager
  const editing = Boolean(form.target)
  const definition = manager.providers.find((provider) => provider.key === form.provider)
  const close = () => { if (!busy && !syncTarget) onClose() }

  return <>
    <Dialog open={open} closeOnEsc={!syncTarget} closeOnOverlay={!syncTarget} title="平台凭据" size="lg" onClose={close}
      description="一份平台凭据可以包含多个键值字段，具体用途由平台接入代码决定。值始终加密保存，不会回显。"
      actions={[{ key: 'close', label: '关闭', variant: 'neutral', status: busy ? 'disabled' : 'normal', onClick: close }]}>
      <div className="credential-manager">
        <div className="credential-manager__toolbar">
          <span>{manager.loading ? '正在加载…' : manager.error ? '凭据暂时无法加载' : `已保存 ${manager.total} 份凭据`}</span>
          <div className="credential-manager__actions">
            <Button variant="neutral" disabled={busy || manager.loading} onClick={() => void manager.load()}>刷新</Button>
            <Button disabled={busy || manager.loading || !manager.providers.length} onClick={manager.startCreate}>新增凭据</Button>
          </div>
        </div>
        <p className="credential-manager__hint">例如，Pixiv 的一份登录凭据可同时包含 PHPSESSID 和其他 Cookie 字段。每份连接可独立开启关注动态收集，共用一个爬虫任务。</p>
        {manager.error ? <div className="credential-manager__error" role="alert">加载失败：{manager.error}</div> : null}
        {!manager.loading && !manager.error && manager.items.length === 0 ? <EmptyState compact kind="channels" message="暂无凭据，添加一份平台凭据开始使用" /> : null}
        <div className="credential-manager__list" aria-busy={manager.loading}>
          {manager.items.map((credential) => <article className="credential-manager__item" key={credential.id}>
            <span className="credential-manager__mark" aria-hidden="true">{credential.provider === 'pixiv' ? 'PX' : credential.provider.slice(0, 2).toUpperCase()}</span>
            <div className="credential-manager__copy">
              <div className="credential-manager__title"><strong>{credential.display_name}</strong>{credential.is_default ? <span className="credential-manager__badge">默认</span> : null}</div>
              <span>{platformName(credential.provider)} · {credential.field_names.length} 个字段</span>
              <small>更新于 {formatTime(credential.updated_at)}</small>
            </div>
            <div className="credential-manager__actions">
              {manager.providers.find((p)=>p.key===credential.provider)?.supports_following?<Button variant="neutral" disabled={busy||manager.loading} onClick={()=>setSyncTarget(credential)}>动态收集</Button>:null}
              {!credential.is_default ? <Button variant="neutral" disabled={busy || manager.loading} aria-label={`将 ${credential.display_name} 设为默认`} onClick={() => void manager.setDefault(credential)}>设为默认</Button> : null}
              <Button variant="neutral" disabled={busy || manager.loading} aria-label={`编辑 ${credential.display_name}`} onClick={() => manager.startEdit(credential)}>编辑</Button>
              <Button variant="danger" disabled={busy || manager.loading} aria-label={`删除 ${credential.display_name}`} onClick={() => manager.askDelete(credential)}>删除</Button>
            </div>
          </article>)}
        </div>
        {manager.pages > 1 ? <div className="credential-manager__pagination">
          <span>第 {manager.page} / {manager.pages} 页</span>
          <Button variant="neutral" disabled={busy || manager.loading || manager.page <= 1} onClick={() => manager.setPage(manager.page - 1)}>上一页</Button>
          <Button variant="neutral" disabled={busy || manager.loading || manager.page >= manager.pages} onClick={() => manager.setPage(manager.page + 1)}>下一页</Button>
        </div> : null}
      </div>
    </Dialog>
    <Dialog open={open && manager.editorOpen} title={editing ? '编辑凭据' : '新增凭据'} size="md" onClose={manager.closeEditor}
      actions={[
        { key: 'cancel', label: '取消', variant: 'neutral', status: busy ? 'disabled' : 'normal', onClick: manager.closeEditor },
        { key: 'save', label: '保存凭据', status: busy ? 'loading' : manager.conflict ? 'disabled' : 'normal', onClick: () => void manager.save() }
      ]}>
      <div className="credential-manager__form">
        <div className="credential-manager__field"><span>平台</span>
          {editing ? <InputField value={definition?.label ?? platformName(form.provider)} readOnly ariaLabel="凭据平台" /> :
            <SelectField options={manager.providers.map((provider) => ({ key: provider.key, label: provider.label }))} value={form.provider} disabled={busy}
              placeholder="选择平台" searchPlaceholder="搜索平台" onChange={(value) => { if (typeof value === 'string' && value) manager.changeProvider(value) }} />}
        </div>
        <p className="credential-manager__hint">{definition?.instructions ?? '请按平台接入代码要求填写字段，系统不会自动推测凭据的用途。'}</p>
        <div className="credential-manager__field"><span>凭据名称</span>
          <InputField value={form.name} placeholder="例如：我的 Pixiv 登录态" ariaLabel="凭据名称" disabled={busy} onChange={(event) => manager.changeForm({ name: event.target.value })} />
        </div>
        <div className="credential-manager__field-toolbar"><strong>凭据字段</strong><Button variant="neutral" disabled={busy} onClick={manager.addField}>添加字段</Button></div>
        <div className="credential-manager__field-list">
          {form.fields.map((row, index) => <div className="credential-manager__kv" key={row.id}>
            <div className="credential-manager__field"><span>字段名</span>
              <InputField value={row.name} readOnly={Boolean(row.originalName)} placeholder="例如 PHPSESSID" ariaLabel={`字段 ${index + 1} 名称`} disabled={busy}
                onChange={(event) => manager.changeField(row.id, { name: event.target.value })} />
            </div>
            <div className="credential-manager__field"><span>{row.originalName ? '更新值（可选）' : '值'}</span>
              <InputField type="password" autoComplete="new-password" value={row.value} placeholder={row.originalName ? '已保存，留空保留原值' : '仅填写此字段的值'} ariaLabel={`字段 ${index + 1} 值`} disabled={busy}
                onChange={(event) => manager.changeField(row.id, { value: event.target.value })} />
            </div>
            <Button variant="neutral" disabled={busy} aria-label={`移除字段 ${index + 1}`} onClick={() => manager.removeField(row.id)}>移除</Button>
          </div>)}
        </div>
        <p className="credential-manager__hint">{editing ? '已有字段的值不会回显。填写新值可更新，留空则保留；移除仅在保存后生效。新增字段可以填写空值。' : '每行填写一个键值对，可添加多个字段。保存时只校验格式，不验证登录态是否有效。'}</p>
        {!editing ? <Checkbox checked={form.makeDefault} disabled={busy} onChange={(makeDefault) => manager.changeForm({ makeDefault })} label="设为此平台默认凭据（首份会自动设为默认）" /> : null}
        {manager.formError ? <div className="credential-manager__error" role="alert">{manager.formError}</div> : null}
      </div>
    </Dialog>
    <Dialog open={open && Boolean(manager.deleteTarget)} title="删除凭据" size="sm" onClose={manager.closeDelete}
      actions={[
        { key: 'cancel', label: '取消', variant: 'neutral', status: busy ? 'disabled' : 'normal', onClick: manager.closeDelete },
        { key: 'delete', label: '删除凭据', variant: 'danger', status: busy ? 'loading' : manager.deleteConflict ? 'disabled' : 'normal', onClick: () => void manager.remove() }
      ]}>
      <p className="credential-manager__delete-copy">确定删除「{manager.deleteTarget?.display_name}」？已收集的候选和图片会保留。</p>
      {manager.deleteTarget?.is_default ? <p className="credential-manager__hint">这是当前默认凭据。删除后不会自动启用其他账号，需要手动设置新的默认凭据。</p> : null}
      {manager.deleteError ? <div className="credential-manager__error" role="alert">{manager.deleteError}</div> : null}
    </Dialog>
    {syncTarget?<CredentialSyncDialog id={syncTarget.id} name={syncTarget.display_name} onClose={()=>setSyncTarget(null)} onUnauthorized={onUnauthorized} onSaved={()=>void manager.load()}/>:null}
  </>
}
