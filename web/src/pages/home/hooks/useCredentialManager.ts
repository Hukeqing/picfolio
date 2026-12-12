import { useCallback, useEffect, useRef, useState } from 'react'
import request from '../../../utils/request'
import toast from '../../../utils/toast'
import { credentialFieldChanges, credentialFieldRow } from '../credentialFields'
import type { CredentialFieldRow } from '../credentialFields'

export type ExternalCredential = {
  id: string
  provider: string
  field_names: string[]
  display_name: string
  is_default: boolean
  created_at: number
  updated_at: number
  version: number
}

type CredentialPage = {
  items: ExternalCredential[]
  page: number
  page_size: number
  total: number
}

type CredentialForm = {
  target: ExternalCredential | null
  provider: string
  name: string
  fields: CredentialFieldRow[]
  makeDefault: boolean
}

const emptyForm = (): CredentialForm => ({
  target: null, provider: 'pixiv', name: '', fields: [], makeDefault: false
})
type CredentialProvider = { key: string; label: string; instructions: string; suggested_fields: string[]; supports_following: boolean }
const PAGE_SIZE = 10

export default function useCredentialManager(open: boolean, onUnauthorized: () => void) {
  const [items, setItems] = useState<ExternalCredential[]>([])
  const [providers, setProviders] = useState<CredentialProvider[]>([])
  const [total, setTotal] = useState(0)
  const [page, setPage] = useState(1)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const [editorOpen, setEditorOpen] = useState(false)
  const [form, setForm] = useState<CredentialForm>(emptyForm)
  const [formError, setFormError] = useState('')
  const [conflict, setConflict] = useState(false)
  const [deleteTarget, setDeleteTarget] = useState<ExternalCredential | null>(null)
  const [deleteError, setDeleteError] = useState('')
  const [deleteConflict, setDeleteConflict] = useState(false)
  const active = useRef(open)
  const currentPage = useRef(page)
  const sequence = useRef(0)
  const mutation = useRef(false)
  const unauthorized = useRef(onUnauthorized)
  active.current = open
  currentPage.current = page
  unauthorized.current = onUnauthorized

  const load = useCallback(async () => {
    if (!active.current) return
    const seq = ++sequence.current
    setLoading(true)
    setError('')
    try {
      const options = {
        onUnauthorized: () => unauthorized.current(),
        onError: (message: string) => { if (active.current && seq === sequence.current) setError(message) }
      }
      const [result, definitions] = await Promise.all([
        request<CredentialPage>(`/api/credentials?page=${currentPage.current}&page_size=${PAGE_SIZE}`, options),
        request<CredentialProvider[]>('/api/credentials/providers', options)
      ])
      if (!active.current || seq !== sequence.current || !result) return
      if (definitions) setProviders(definitions)
      const lastPage = Math.max(1, Math.ceil(result.total / PAGE_SIZE))
      if (currentPage.current > lastPage) {
        setPage(lastPage)
        return
      }
      setItems(result.items)
      setTotal(result.total)
    } finally {
      if (active.current && seq === sequence.current) setLoading(false)
    }
  }, [])

  useEffect(() => {
    if (open) void load()
    else {
      ++sequence.current
      setForm(emptyForm())
      setEditorOpen(false)
      setDeleteTarget(null)
      setItems([])
      setTotal(0)
      setPage(1)
      setError('')
    }
    return () => { ++sequence.current }
  }, [open, page, load])

  const startCreate = () => {
    const definition = providers[0]
    setForm({ ...emptyForm(), provider: definition?.key ?? 'pixiv', fields: (definition?.suggested_fields ?? ['']).map((name) => credentialFieldRow(name)) })
    setFormError('')
    setConflict(false)
    setEditorOpen(true)
  }
  const startEdit = (credential: ExternalCredential) => {
    setForm({
      target: credential,
      provider: credential.provider,
      name: credential.display_name,
      fields: credential.field_names.map((name) => credentialFieldRow(name, true)),
      makeDefault: false
    })
    setFormError('')
    setConflict(false)
    setEditorOpen(true)
  }
  const closeEditor = () => {
    if (mutation.current) return
    setForm(emptyForm())
    setEditorOpen(false)
  }
  const changeForm = (values: Partial<CredentialForm>) => setForm((old) => ({ ...old, ...values }))
  const changeProvider = (provider: string) => changeForm({ provider, fields: (providers.find((p) => p.key === provider)?.suggested_fields ?? ['']).map((name) => credentialFieldRow(name)) })
  const changeField = (id: number, values: Partial<CredentialFieldRow>) => setForm((old) => ({ ...old, fields: old.fields.map((row) => row.id === id ? { ...row, ...values } : row) }))
  const addField = () => setForm((old) => ({ ...old, fields: [...old.fields, credentialFieldRow()] }))
  const removeField = (id: number) => setForm((old) => ({ ...old, fields: old.fields.filter((row) => row.id !== id) }))

  const begin = () => {
    if (mutation.current) return false
    mutation.current = true
    setBusy(true)
    ++sequence.current
    return true
  }
  const finish = () => { mutation.current = false; setBusy(false) }

  const save = async () => {
    const provider = form.provider
    if (!form.name.trim() || !provider) {
      setFormError('请填写平台和凭据名称。')
      return
    }
    let changes: ReturnType<typeof credentialFieldChanges>
    try { changes = credentialFieldChanges(form.fields, form.target?.field_names) }
    catch (error) { setFormError(error instanceof Error ? error.message : '凭据字段无效。'); return }
    if (!form.target && !Object.keys(changes.secret).length) { setFormError('请至少添加一个凭据字段。'); return }
    if (conflict || !begin()) return
    setFormError('')
    const target = form.target
    const input = target
      ? { expected_version: target.version, display_name: form.name, ...(Object.keys(changes.secret).length ? { secret: changes.secret } : {}), remove_fields: changes.remove_fields }
      : { provider, display_name: form.name, secret: changes.secret, make_default: form.makeDefault }
    try {
      const result = await request<ExternalCredential>(target ? `/api/credentials/${encodeURIComponent(target.id)}` : '/api/credentials', {
        method: target ? 'PATCH' : 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(input),
        onUnauthorized: () => unauthorized.current(),
        onError: (message, status) => {
          setFormError(status === 409 ? '凭据已发生变化，请取消后重新打开编辑。当前输入未提交。' : message)
          if (status === 409) setConflict(true)
        }
      })
      if (result) {
        setForm(emptyForm())
        setEditorOpen(false)
        toast(target ? '凭据已更新。' : '凭据已加密保存。', { type: 'success' })
      }
      await load()
    } finally { finish() }
  }

  const setDefault = async (credential: ExternalCredential) => {
    if (!begin()) return
    try {
      const result = await request<ExternalCredential>(`/api/credentials/${encodeURIComponent(credential.id)}/default`, {
        method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ expected_version: credential.version }),
        onUnauthorized: () => unauthorized.current()
      })
      if (result) toast('已设置为此平台的默认凭据。', { type: 'success' })
      await load()
    } finally { finish() }
  }

  const askDelete = (credential: ExternalCredential) => {
    setDeleteTarget(credential)
    setDeleteError('')
    setDeleteConflict(false)
  }
  const closeDelete = () => { if (!mutation.current) setDeleteTarget(null) }
  const remove = async () => {
    if (!deleteTarget || deleteConflict || !begin()) return
    try {
      const result = await request(`/api/credentials/${encodeURIComponent(deleteTarget.id)}?expected_version=${deleteTarget.version}`, {
        method: 'DELETE', expect: 'none', onUnauthorized: () => unauthorized.current(),
        onError: (message, status) => {
          setDeleteError(status === 409 ? '凭据已发生变化，请取消后重新选择要删除的凭据。' : message)
          if (status === 409) setDeleteConflict(true)
        }
      })
      if (result) {
        setDeleteTarget(null)
        toast('凭据已删除。', { type: 'success' })
      }
      await load()
    } finally { finish() }
  }

  return {
    items, providers, total, page, setPage, pages: Math.max(1, Math.ceil(total / PAGE_SIZE)), loading, error, busy,
    load, editorOpen, form, changeForm, formError, conflict, startCreate, startEdit, closeEditor, save,
    setDefault, deleteTarget, deleteError, deleteConflict, askDelete, closeDelete, remove,
    changeProvider, changeField, addField, removeField
  }
}
