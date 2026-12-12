import { useEffect, useState } from 'react'
import Dialog from '../../../component/dialog'
import Button from '../../../component/button'
import InputField from '../../../component/input-field'
import Switch from '../../../component/switch'
import useCredentialSync from '../hooks/useCredentialSync'

type Props = { id: string | null; name: string; onClose: () => void; onUnauthorized: () => void; onSaved: () => void }
const time = (value?: number | null) => value ? new Date(value * 1000).toLocaleString() : '—'

export default function CredentialSyncDialog({ id, name, onClose, onUnauthorized, onSaved }: Props) {
  const sync = useCredentialSync(id, onUnauthorized, onSaved)
  const [confirm, setConfirm] = useState(false)
  useEffect(() => { setConfirm(false) }, [id])
  const s = sync.status
  return <>
    <Dialog open={id !== null} title={`动态收集 · ${name}`} size="md"
      closeOnEsc={!confirm} closeOnOverlay={!confirm} onClose={() => { if (!sync.busy) onClose() }} actions={[
        { key: 'close', label: '关闭', variant: 'neutral', status: sync.busy ? 'disabled' : 'normal', onClick: onClose },
        { key: 'save', label: '保存设置', status: sync.busy ? 'loading' : !s || sync.conflict ? 'disabled' : 'normal', onClick: () => void sync.mutate('save') }
      ]}>
      <div className="credential-manager__form">
        <p className="credential-manager__hint">关注关系在 Pixiv 管理。开启后定时发现关注用户的插画／漫画，下载完成后由你确认导入。所有连接共用一个后台任务。</p>
        {s ? <>
          <Switch checked={sync.enabled} disabled={sync.busy} label="收集关注动态" onChange={sync.setEnabled} />
          <InputField value={sync.limit} type="number" disabled={sync.busy || Boolean(s.state.attempt_at) || s.state.initial_complete} leftText="首次回溯链接数" ariaLabel="首次回溯链接数" onChange={(event) => sync.setLimit(event.target.value)} />
          <p className="credential-manager__hint">0 表示只收集以后更新。数量按作品链接计算；开始同步后需重新建立基线才能更改。</p>
          <dl className="credential-sync__facts">
            <div><dt>平台账号</dt><dd>{s.state.account_key || '首次检查时验证'}</dd></div>
            <div><dt>同步状态</dt><dd>{s.state.blocked === 'account_changed' ? '账号已变化' : s.state.blocked === 'authentication' ? '需更新凭据' : s.state.gap_detected ? '需要确认同步缺口' : !s.enabled ? '未开启' : s.state.manual_requested ? '已请求检查' : s.state.initial_complete ? '增量收集中' : '等待建立基线'}</dd></div>
            <div><dt>最后扫描作品 ID</dt><dd>{s.last_scanned_id || '尚未建立'}</dd></div>
            <div><dt>最近检查</dt><dd>{time(s.state.attempt_at)}</dd></div>
            <div><dt>完整成功</dt><dd>{time(s.state.success_at)}</dd></div>
            <div><dt>下次检查</dt><dd>{time(s.next_sync_at)}</dd></div>
          </dl>
          {s.state.error ? <div className="credential-manager__error" role="status">{s.state.error}</div> : null}
          <div className="credential-manager__actions">
            <Button variant="neutral" disabled={sync.busy || !s.enabled || sync.conflict || Boolean(s.state.blocked) || s.state.gap_detected} onClick={() => void sync.mutate('run')}>立即检查更新</Button>
            <Button variant="neutral" disabled={sync.busy || sync.conflict} onClick={() => setConfirm(true)}>重新建立基线</Button>
          </div>
        </> : !sync.error ? <p>正在加载…</p> : null}
        {sync.error ? <div className="credential-manager__error" role="alert">{sync.error}</div> : null}
        <Button variant="neutral" disabled={sync.busy} onClick={() => void sync.load()}>重新加载状态</Button>
      </div>
    </Dialog>
    <Dialog open={id !== null && confirm} title="重新建立同步基线" size="sm"
      onClose={() => { if (!sync.busy) setConfirm(false) }} actions={[
        { key: 'cancel', label: '取消', variant: 'neutral', status: sync.busy ? 'disabled' : 'normal', onClick: () => setConfirm(false) },
        { key: 'confirm', label: '确认重设', status: sync.busy ? 'loading' : sync.conflict ? 'disabled' : 'normal', onClick: async () => { if (await sync.mutate('reset')) setConfirm(false) } }
      ]}>
      <p>将清除扫描起点并重新验证账号。首次回溯为 0 时，从当前最新位置开始；为 N 时，重新回溯最近 N 个作品。已有候选、图片和导入结果保留，重复链接会去重。重设后可修改首次回溯数量并保存设置。</p>
      {sync.error ? <p className="credential-manager__error" role="alert">{sync.error}</p> : null}
    </Dialog>
  </>
}
