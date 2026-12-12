import UserActionCard from './UserActionCard'
import { useRef, useState } from 'react'
import type { CurrentUser } from '../../../App'
import Dialog from '../../../component/dialog'
import InputField from '../../../component/input-field'
import request from '../../../utils/request'
import toast from '../../../utils/toast'

type Props = { currentUser: CurrentUser | null | undefined; onCurrentUserChange: (user: CurrentUser) => void; onUnauthorized: () => void }

export default function RenameUserSection({ currentUser, onCurrentUserChange, onUnauthorized }: Props) {
  const allowed = currentUser?.role === 'ADMIN' && currentUser.allowed_actions?.includes('update_username')
  const [open, setOpen] = useState(false)
  const [username, setUsername] = useState('')
  const [nextName, setNextName] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const submitting = useRef(false)
  const close = () => { if (!submitting.current) setOpen(false) }
  const save = async () => {
    if (!allowed || !currentUser || submitting.current) return
    const previous = username.trim()
    const next = nextName.trim()
    if (!previous || !next || Array.from(next).length > 64 || /[\u0000-\u001f\u007f-\u009f]/u.test(next)) {
      setError('请输入原用户名；新用户名为 1–64 个字符，不能包含控制字符。')
      return
    }
    submitting.current = true
    setBusy(true)
    setError('')
    try {
      const result = await request<{ username: string }>('/api/user/username', {
        method: 'PUT', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username: previous, new_username: next }), onError: setError, onUnauthorized
      })
      if (!result) return
      if (previous === currentUser.username) onCurrentUserChange({ ...currentUser, username: result.username })
      setOpen(false)
      toast('用户名已更新，该账号下次登录请使用新用户名。', { type: 'success' })
    } finally {
      submitting.current = false
      setBusy(false)
    }
  }
  if (!allowed) return null
  return <>
    <UserActionCard icon="name" label="修改用户名" buttonLabel="修改用户名" onClick={() => { setUsername(currentUser.username); setNextName(''); setError(''); setOpen(true) }} />
    <Dialog open={open} title="修改用户名" description="修改后使用新用户名登录，密码和已有登录会话保留。" onClose={close}
      closeOnEsc={!busy} closeOnOverlay={!busy} actions={[
        { key: 'cancel', label: '取消', variant: 'neutral', status: busy ? 'disabled' : 'normal', onClick: close },
        { key: 'save', label: '保存用户名', variant: 'primary', status: busy ? 'loading' : 'normal', onClick: () => void save() }
      ]}>
      <form className="home__user-form" onSubmit={(event) => { event.preventDefault(); void save() }}>
        <InputField leftText="当前用户名" ariaLabel="待修改用户的当前用户名" value={username} onChange={(event) => setUsername(event.target.value)} disabled={busy} />
        <InputField leftText="新用户名" value={nextName} onChange={(event) => setNextName(event.target.value)} disabled={busy} />
        {error ? <p className="home__error" role="alert">{error}</p> : null}
      </form>
    </Dialog>
  </>
}
