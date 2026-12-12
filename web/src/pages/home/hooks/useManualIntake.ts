import { useEffect, useRef, useState } from 'react'
import request from '../../../utils/request'

const maxLinks = 1000

type Credential = { id: string; display_name: string; is_default: boolean }
type IntakeReference = { status: 'added'; id: number } | { status: 'existing'; id: number; intake_status: string }
type Outcome = IntakeReference | { status: 'duplicate' | 'invalid' }
type BatchSummary = Record<Outcome['status'], number> & { records: (IntakeReference & { link: string })[] }

export function useManualIntake(onUnauthorized: () => void, onAdded: () => Promise<void>) {
  const [open, setOpen] = useState(false)
  const [text, setText] = useState('')
  const [credential, setCredential] = useState('')
  const [credentials, setCredentials] = useState<Credential[]>([])
  const [loading, setLoading] = useState(false)
  const [saving, setSaving] = useState(false)
  const [result, setResult] = useState<BatchSummary | null>(null)
  const [error, setError] = useState('')
  const lock = useRef(false)
  const credentialLoad = useRef(0)

  // Preserve punctuation inside a URL, such as a comma in its query string.
  const links = text.split(/\s+|[,，;；](?=\s|https?:\/\/|(?:\/\/)?(?:[a-z0-9-]+\.)+[a-z]{2,}\/|$)/i).filter(Boolean)
  const limitExceeded = links.length > maxLinks
  const needsPixivCredential = links.some((link) => {
    try {
      const url = new URL(/^[a-z][a-z\d+.-]*:/i.test(link) ? link : 'https://' + link.replace(/^\/\//, ''))
      return url.protocol === 'https:' && (url.hostname === 'pixiv.net' || url.hostname === 'www.pixiv.net')
    } catch {
      return false
    }
  })
  const canSubmit = links.length > 0 && !limitExceeded && (!needsPixivCredential || Boolean(credential && !loading))

  const edit = (value: string) => {
    setText(value)
    setResult(null)
    setError('')
  }

  const show = () => {
    setOpen(true)
    edit('')
    setCredential('')
    setCredentials([])
    setLoading(false)
  }

  useEffect(() => {
    if (!open || !needsPixivCredential) return
    const sequence = ++credentialLoad.current
    setLoading(true)
    const loadCredentials = async () => {
      try {
        const items: Credential[] = []
        for (let page = 1; ; page += 1) {
          const response = await request<{ items: Credential[]; total: number }>(
            '/api/credentials?provider=pixiv&page_size=100&page=' + page,
            { onUnauthorized, onError: (message) => {
              if (sequence === credentialLoad.current) setError(message)
            } }
          )
          if (!response || sequence !== credentialLoad.current) return
          items.push(...response.items)
          if (!response.items.length || items.length >= response.total) break
        }
        setCredentials(items)
        setCredential((current) => items.some((item) => item.id === current)
          ? current
          : (items.find((item) => item.is_default) ?? items[0])?.id ?? '')
      } finally {
        if (sequence === credentialLoad.current) setLoading(false)
      }
    }
    void loadCredentials()
    return () => { credentialLoad.current += 1 }
  }, [open, needsPixivCredential, onUnauthorized])

  const close = () => {
    if (lock.current) return
    setOpen(false)
  }

  const submit = async () => {
    if (lock.current || !canSubmit) return
    lock.current = true
    setSaving(true)
    setError('')
    try {
      const response = await request<{ results: Outcome[] }>('/api/intakes/batch', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ source_urls: links, ...(needsPixivCredential ? { credential_id: credential } : {}) }),
        timeoutMs: 0,
        onUnauthorized,
        onError: setError
      })
      if (!response) return
      const counts: BatchSummary = { added: 0, existing: 0, duplicate: 0, invalid: 0, records: [] }
      const invalidLinks: string[] = []
      response.results.forEach((outcome, index) => {
        const { status } = outcome
        if (status === 'added' || status === 'existing') counts.records.push({ ...outcome, link: links[index] })
        counts[status] += 1
        if (status === 'invalid') invalidLinks.push(links[index])
      })
      setText(invalidLinks.join('\n'))
      setResult(counts)
      if (counts.added) await onAdded()
    } finally {
      lock.current = false
      setSaving(false)
    }
  }

  return {
    open, show, close, text, edit, credential, setCredential, credentials,
    loading, saving, result, error, needsPixivCredential, maxLinks, limitExceeded, linkCount: links.length, canSubmit, submit
  }
}
