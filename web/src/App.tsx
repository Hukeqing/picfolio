import {useCallback, useEffect, useState} from 'react'
import HomePage from './pages/home'
import ComponentsShowcasePage from './pages/components-showcase'
import LoginPage from './pages/login'
import { ContextMenuProvider } from './component/context-menu'
import request from './utils/request'
import './component/control-tokens.css'
import './App.css'

export type CurrentUser = {
  username: string
  role: string
  menu: MenuItem[]
  allowed_actions?: string[]
}

export type MenuItem = {
  code: string
  name: string
  subMenu?: MenuItem[]
}

type PageProps = {
  onNavigate: (path: string, options?: { replace?: boolean }) => void
  pathname: string
  currentUser: CurrentUser | null | undefined
  onLoginSuccess: (nextUser: CurrentUser) => void
  onLogout: () => void
}

const PICTURES_LIST_RETURN_KEY = 'picfolio:lastPicturesListUrl'

const getCurrentPath = () => {
  const normalized = window.location.pathname.replace(/\/+$/, '')
  return normalized === '' ? '/' : normalized
}

const getCurrentUrl = () => `${getCurrentPath()}${window.location.search}`

type RouteConfig = {
  pattern: RegExp
  page: (props: PageProps) => JSX.Element
}

const routeConfig: RouteConfig[] = [
  {pattern: /^\/$/, page: HomePage},
  {pattern: /^\/pictures(?:\/\d+)?$/, page: HomePage},
  {pattern: /^\/tags(?:\/\d+)?$/, page: HomePage},
  {pattern: /^\/settings$/, page: HomePage},
  {pattern: /^\/intakes$/, page: HomePage},
  {pattern: /^\/channels$/, page: HomePage},
  {pattern: /^\/similar(?:\/\d+)?$/, page: HomePage},
  {pattern: /^\/trash$/, page: HomePage},
  {pattern: /^\/me$/, page: HomePage},
  {pattern: /^\/components(?:\/[^/]+)?$/, page: ComponentsShowcasePage},
  {pattern: /^\/login$/, page: LoginPage}
]

const resolvePage = (path: string): ((props: PageProps) => JSX.Element) =>
  routeConfig.find((route) => route.pattern.test(path))?.page ?? HomePage

const App = () => {
  const [pathname, setPathname] = useState<string>(() => getCurrentPath())
  const [currentUser, setCurrentUser] = useState<CurrentUser | null | undefined>(undefined)

  useEffect(() => {
    const handlePopState = () => setPathname(getCurrentPath())
    window.addEventListener('popstate', handlePopState)
    return () => window.removeEventListener('popstate', handlePopState)
  }, [])

  const navigate = useCallback((path: string, options?: { replace?: boolean }) => {
    const isPicturesDetailPath = /^\/pictures\/\d+(?:\?.*)?$/.test(path)
    const currentUrl = getCurrentUrl()
    const nextPath = isPicturesDetailPath && getCurrentPath() === '/pictures' && !path.includes('?')
      ? `${path}${window.location.search}`
      : path
    if (nextPath === currentUrl) return
    if (isPicturesDetailPath && getCurrentPath() === '/pictures') {
      window.sessionStorage.setItem(PICTURES_LIST_RETURN_KEY, currentUrl)
    }
    const nextState = isPicturesDetailPath
      ? {
          picfolioReturnTo: getCurrentPath() === '/pictures'
            ? currentUrl
            : window.sessionStorage.getItem(PICTURES_LIST_RETURN_KEY) || '/pictures'
        }
      : {}
    if (options?.replace) {
      window.history.replaceState(nextState, '', nextPath)
    } else {
      window.history.pushState(nextState, '', nextPath)
    }
    setPathname(getCurrentPath())
  }, [])

  const handleLogout = useCallback(() => {
    document.cookie = 'session-id=; Max-Age=0; path=/'
    setCurrentUser(null)
    navigate('/login')
  }, [navigate])

  useEffect(() => {
    let isActive = true

    const checkSession = async () => {
      const data = await request<CurrentUser>('/api/user/check', {
        onUnauthorized: () => {
          if (!isActive) return
          setCurrentUser(null)
          navigate('/login')
        },
        validate: (payload) => {
          if (!payload || typeof (payload as CurrentUser).username !== 'string') {
            return 'Invalid server response.'
          }
          return true
        }
      })
      if (!isActive) return
      if (!data || typeof (data as CurrentUser).username !== 'string') {
        setCurrentUser(null)
        return
      }
      setCurrentUser({
        username: (data as CurrentUser).username,
        role: (data as CurrentUser).role,
        menu: (data as CurrentUser).menu ?? [],
        allowed_actions: (data as CurrentUser).allowed_actions ?? []
      })
    }

    void checkSession()

    return () => {
      isActive = false
    }
  }, [])

  const CurrentPage = resolvePage(pathname)
  return (
    <ContextMenuProvider>
      <CurrentPage
        onNavigate={navigate}
        pathname={pathname}
        currentUser={currentUser}
        onLoginSuccess={(nextUser) => {
          setCurrentUser(nextUser)
        }}
        onLogout={handleLogout}
      />
    </ContextMenuProvider>
  )
}

export default App
