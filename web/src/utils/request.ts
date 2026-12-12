import toast from './toast.js'

type RequestOptions = {
  method?: string
  headers?: HeadersInit
  body?: BodyInit | null
  credentials?: RequestCredentials
  expect?: 'auto' | 'json' | 'text' | 'none'
  timeoutMs?: number
  onUnauthorized?: () => void
  onError?: (message: string, status?: number) => void
  onFailure?: (message: string, status?: number) => void
  validate?: (data: unknown) => boolean | string | null | undefined
}

type DownloadOptions = RequestOptions & {
  filename?: string
}

type CopyImagesOptions = Pick<RequestOptions, 'credentials' | 'onUnauthorized'>

const defaultFailMessage = (status?: number) =>
  status ? `Request failed (${status})` : 'Request failed.'

const REQUEST_TIMEOUT_MS = 5000

type RequestFailureReason = 'http' | 'timeout' | 'network' | 'invalid' | 'validation'

type RequestFailure = {
  url: string
  method: string
  message: string
  status?: number
  reason: RequestFailureReason
}

type RequestFailureListener = (failure: RequestFailure) => void

const failureListeners = new Set<RequestFailureListener>()

export const addRequestFailureListener = (listener: RequestFailureListener) => {
  failureListeners.add(listener)
  return () => failureListeners.delete(listener)
}

const notifyFailure = (failure: RequestFailure) => {
  failureListeners.forEach((listener) => {
    listener(failure)
  })
}

const handleRequestFailure = ({
  url,
  method,
  message,
  status,
  reason,
  onError,
  onFailure,
  onUnauthorized
}: RequestFailure & Pick<RequestOptions, 'onError' | 'onFailure' | 'onUnauthorized'>) => {
  toast(message, { type: 'error' })
  onError?.(message, status)
  onFailure?.(message, status)
  notifyFailure({
    url,
    method,
    message,
    status,
    reason
  })
  if (status === 401) {
    if (onUnauthorized) {
      onUnauthorized()
    } else {
      window.location.href = '/login'
    }
  }
}

const parseContentDispositionFilename = (value: string | null) => {
  if (!value) return ''
  const utf8Match = value.match(/filename\*=UTF-8''([^;]+)/i)
  if (utf8Match?.[1]) {
    try {
      return decodeURIComponent(utf8Match[1])
    } catch {
      return utf8Match[1]
    }
  }
  const basicMatch = value.match(/filename="?([^"]+)"?/i)
  return basicMatch?.[1] ?? ''
}

const toClipboardPng = async (blob: Blob): Promise<Blob> => {
  if (blob.type === 'image/png') return blob

  const bitmap = await createImageBitmap(blob)
  try {
    const canvas = document.createElement('canvas')
    canvas.width = bitmap.width
    canvas.height = bitmap.height
    const context = canvas.getContext('2d')
    if (!context) throw new Error('无法创建图片剪贴板数据。')

    context.drawImage(bitmap, 0, 0)
    return await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob((pngBlob) => {
        if (pngBlob) {
          resolve(pngBlob)
          return
        }
        reject(new Error('无法转换图片格式。'))
      }, 'image/png')
    })
  } finally {
    bitmap.close()
  }
}

const blobToDataUrl = async (blob: Blob): Promise<string> => new Promise((resolve, reject) => {
  const reader = new FileReader()
  reader.addEventListener('load', () => resolve(String(reader.result)))
  reader.addEventListener('error', () => reject(reader.error ?? new Error('无法读取图片数据。')))
  reader.readAsDataURL(blob)
})

export function request(
  url: string,
  options: RequestOptions & { expect: 'none' }
): Promise<boolean | null>
export function request<T = unknown>(
  url: string,
  options?: RequestOptions
): Promise<T | null>
export async function request<T = unknown>(
  url: string,
  options: RequestOptions = {}
): Promise<T | string | boolean | null> {
  const {
    method = 'GET',
    headers,
    body,
    credentials = 'include',
    expect = 'auto',
    timeoutMs = REQUEST_TIMEOUT_MS,
    onUnauthorized,
    onError,
    onFailure
  } = options

  const controller = new AbortController()
  const timeoutId = timeoutMs > 0 ? window.setTimeout(() => controller.abort(), timeoutMs) : undefined

  try {
    const response = await fetch(url, {
      method,
      headers,
      body,
      credentials,
      signal: controller.signal
    })

    if (!response.ok) {
      let message = ''
      try {
        message = (await response.text()).trim()
      } catch {
        message = ''
      }
      if (!message) message = defaultFailMessage(response.status)
      handleRequestFailure({
        url,
        method,
        message,
        status: response.status,
        reason: 'http',
        onError,
        onFailure,
        onUnauthorized
      })
      return null
    }

    if (expect === 'none') return true

    const contentType = response.headers.get('content-type') || ''
    const isJson = contentType.includes('application/json')

    if (expect === 'text' || (!isJson && expect === 'auto')) {
      const text = await response.text()
      return text.trim() ? text : null
    }

    if (isJson || expect === 'json' || expect === 'auto') {
      try {
        const data = (await response.json()) as T
        if (options.validate) {
          const verdict = options.validate(data)
          if (verdict === false || typeof verdict === 'string') {
          const message =
              typeof verdict === 'string' ? verdict : defaultFailMessage(response.status)
            handleRequestFailure({
              url,
              method,
              message,
              status: response.status,
              reason: 'validation',
              onError,
              onFailure
            })
            return null
          }
        }
        return data ?? null
      } catch {
        const message = 'Invalid server response.'
        handleRequestFailure({
          url,
          method,
          message,
          status: response.status,
          reason: 'invalid',
          onError,
          onFailure
        })
        return null
      }
    }

    return null
  } catch (error) {
    const isTimeout = error instanceof DOMException && error.name === 'AbortError'
    const message = isTimeout ? 'Request timeout.' : 'Network error.'
    handleRequestFailure({
      url,
      method,
      message,
      reason: isTimeout ? 'timeout' : 'network',
      onError,
      onFailure
    })
    return null
  } finally {
    if (timeoutId !== undefined) window.clearTimeout(timeoutId)
  }
}

export const downloadFile = async (
  url: string,
  options: DownloadOptions = {}
): Promise<boolean> => {
  const {
    method = 'GET',
    headers,
    body,
    credentials = 'include',
    filename,
    onUnauthorized,
    onError,
    onFailure
  } = options

  const controller = new AbortController()
  const timeoutId = window.setTimeout(() => controller.abort(), REQUEST_TIMEOUT_MS)

  try {
    const response = await fetch(url, {
      method,
      headers,
      body,
      credentials,
      signal: controller.signal
    })

    if (!response.ok) {
      let message = ''
      try {
        message = (await response.text()).trim()
      } catch {
        message = ''
      }
      if (!message) message = defaultFailMessage(response.status)
      handleRequestFailure({
        url,
        method,
        message,
        status: response.status,
        reason: 'http',
        onError,
        onFailure,
        onUnauthorized
      })
      return false
    }

    const blob = await response.blob()
    const objectUrl = window.URL.createObjectURL(blob)
    const anchor = document.createElement('a')
    anchor.href = objectUrl
    anchor.download =
      filename ||
      parseContentDispositionFilename(response.headers.get('content-disposition')) ||
      'download'
    document.body.appendChild(anchor)
    anchor.click()
    anchor.remove()
    window.setTimeout(() => window.URL.revokeObjectURL(objectUrl), 0)
    return true
  } catch (error) {
    const isTimeout = error instanceof DOMException && error.name === 'AbortError'
    const message = isTimeout ? 'Request timeout.' : 'Network error.'
    handleRequestFailure({
      url,
      method,
      message,
      reason: isTimeout ? 'timeout' : 'network',
      onError,
      onFailure
    })
    return false
  } finally {
    window.clearTimeout(timeoutId)
  }
}

export const copyImagesToClipboard = async (
  urls: string[],
  options: CopyImagesOptions = {}
): Promise<boolean> => {
  if (!urls.length) return false

  if (!navigator.clipboard?.write || typeof ClipboardItem === 'undefined') {
    toast('当前浏览器不支持复制图片。', { type: 'error' })
    return false
  }

  const controller = new AbortController()
  const timeoutId = window.setTimeout(() => controller.abort(), 30_000)

  try {
    const imageBlobs = await Promise.all(urls.map(async (url) => {
      const response = await fetch(url, {
        credentials: options.credentials ?? 'include',
        signal: controller.signal
      })

      if (response.status === 401) {
        options.onUnauthorized?.()
        throw new Error('登录已过期。')
      }
      if (!response.ok) {
        throw new Error(defaultFailMessage(response.status))
      }

      const blob = await response.blob()
      if (!blob.type.startsWith('image/')) {
        throw new Error('该文件不是可复制的图片。')
      }
      return toClipboardPng(blob)
    }))

    if (imageBlobs.length === 1) {
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': imageBlobs[0] })])
    } else {
      // Chromium only supports one ClipboardItem. A single HTML payload preserves every selected image.
      const imageDataUrls = await Promise.all(imageBlobs.map(blobToDataUrl))
      const html = imageDataUrls.map((src) => `<img src="${src}" alt="" />`).join('')
      await navigator.clipboard.write([
        new ClipboardItem({
          'text/html': new Blob([html], { type: 'text/html' })
        })
      ])
    }
    toast(urls.length > 1 ? `已复制 ${urls.length} 张图片。` : '图片已复制。', { type: 'success' })
    return true
  } catch (error) {
    const isTimeout = error instanceof DOMException && error.name === 'AbortError'
    const message = isTimeout
      ? '复制图片超时。'
      : error instanceof Error && error.message
        ? `复制图片失败：${error.message}`
        : '复制图片失败。'
    toast(message, { type: 'error' })
    return false
  } finally {
    window.clearTimeout(timeoutId)
  }
}

export default request
