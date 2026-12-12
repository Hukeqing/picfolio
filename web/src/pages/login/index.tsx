import { useMemo, useState } from 'react'
import type { MouseEvent } from 'react'
import type { CurrentUser } from '../../App'
import InputField from '../../component/input-field'
import Button from '../../component/button'
import Logo from '../../component/logo'
import request from '../../utils/request'
import './style.css'

type LoginPageProps = {
  onNavigate: (path: string) => void
  pathname: string
  currentUser: CurrentUser | null | undefined
  onLoginSuccess: (nextUser: CurrentUser) => void
  onLogout: () => void
}

type LoginResponse = {
  username: string
  role: string
  menu: CurrentUser['menu']
  allowed_actions?: CurrentUser['allowed_actions']
}

const LoginPage = ({ onNavigate, onLoginSuccess }: LoginPageProps) => {
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [submitStatus, setSubmitStatus] = useState<'normal' | 'loading'>('normal')
  const [errorMessage, setErrorMessage] = useState('')

  const isUsernameInvalid = username.trim() === ''
  const isPasswordInvalid = password.trim() === ''
  const canSubmit = !isUsernameInvalid && !isPasswordInvalid && submitStatus !== 'loading'

  const helperText = useMemo(() => {
    if (errorMessage) return errorMessage
    if (submitStatus === 'loading') return 'Signing in...'
    return 'Use any non-empty username and password.'
  }, [errorMessage, submitStatus])

  const handleSubmit = async () => {
    if (!canSubmit) {
      setErrorMessage('Please enter username and password.')
      return
    }

    setErrorMessage('')
    setSubmitStatus('loading')
    try {
      const data = await request<LoginResponse>('/api/user/login', {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json'
        },
        body: JSON.stringify({
          username: username.trim(),
          password
        }),
        onError: (message) => {
          setErrorMessage(message || 'Login failed.')
        },
        onUnauthorized: () => {
          onNavigate('/login')
        },
        validate: (payload) => {
          if (!payload || typeof (payload as LoginResponse).username !== 'string') {
            return 'Invalid server response.'
          }
          return true
        }
      })

      if (!data) return

      onLoginSuccess({
        username: (data as LoginResponse).username,
        role: (data as LoginResponse).role,
        menu: (data as LoginResponse).menu ?? [],
        allowed_actions: (data as LoginResponse).allowed_actions ?? []
      })
      onNavigate('/')
    } finally {
      setSubmitStatus('normal')
    }
  }

  const handleBackHome = (event: MouseEvent<HTMLAnchorElement>) => {
    event.preventDefault()
    onNavigate('/')
  }

  return (
    <main className="login">
      <section className="login__card">
        <Logo />
        <h1 className="login__title">Sign In</h1>
        <p className="login__desc">登录拾绘 Picfolio，管理你的图片收藏。</p>

        <div className="login__fields">
          <InputField
            value={username}
            onChange={(event) => {
              setUsername(event.target.value)
              if (errorMessage) setErrorMessage('')
            }}
            placeholder="Username"
            status={errorMessage && isUsernameInvalid ? 'error' : 'normal'}
            leftText="User"
          />

          <InputField
            type="password"
            value={password}
            onChange={(event) => {
              setPassword(event.target.value)
              if (errorMessage) setErrorMessage('')
            }}
            placeholder="Password"
            status={errorMessage && isPasswordInvalid ? 'error' : 'normal'}
            leftText="Pass"
          />
        </div>

        <p className={`login__helper ${errorMessage ? 'login__helper--error' : ''}`}>{helperText}</p>

        <div className="login__actions">
          <Button variant="primary" status={submitStatus} onClick={handleSubmit}>
            Sign In
          </Button>
          <a className="login__link" href="/" onClick={handleBackHome}>
            Back Home
          </a>
        </div>
      </section>
    </main>
  )
}

export default LoginPage
