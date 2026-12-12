import { useCallback, useEffect, useRef, useState } from 'react'
import request from '../../../utils/request'
import toast from '../../../utils/toast'
import type { IntakeTask } from '../types'

import { createdTagId, matchedTagIds, mergeSuggestedTags, TagSuggestionSession, sourceTagCreatePayload, intakeMatchTerms } from '../tagAliasSuggestions'
import type { TagMatch } from '../tagAliasSuggestions'

export function useIntakeTagSuggestions(detail: IntakeTask | null, onUnauthorized: () => void, onTagsChange: () => Promise<void>, artistName = '') {
  const [selectedTagIds, setSelectedTagIds] = useState<number[]>([])
  const [matches, setMatches] = useState<TagMatch[]>([])
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')
  const [savingTag, setSavingTag] = useState(false)
  const session = useRef(new TagSuggestionSession())
  const key = detail ? `${detail.id}:${detail.status}:${detail.review_decision}` : ''

  const matchTags = useCallback(async (intake: IntakeTask, prefill: boolean, contextKey: string) => {
    const terms = intakeMatchTerms(intake.metadata.tags, artistName)
    const token = session.current.begin()
    setError('')
    setMatches([])
    if (!terms.length) { setLoading(false); return }
    setLoading(true)
    // Adding the artist must not push a full source-tag list over the API's 100-term limit.
    const batches: string[][] = []
    for (let offset = 0; offset < terms.length; offset += 100) batches.push(terms.slice(offset, offset + 100))
    const responses = await Promise.all(batches.map((batch) => request<TagMatch[]>('/api/tag/match', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ terms: batch }), onUnauthorized
    })))
    const data = responses.every((response) => response != null) ? responses.flatMap((response) => response ?? []) : null
    if (!session.current.accepts(token) || session.current.key !== contextKey) return
    setLoading(false)
    if (!data) { setError('来源标签匹配失败，可以手动选择导入标签，或重新匹配。'); return }
    setMatches(data)
    if (prefill && !session.current.edited) setSelectedTagIds(matchedTagIds(data))
    return data
  }, [onUnauthorized, artistName])

  useEffect(() => {
    session.current.open(key)
    setSelectedTagIds(detail?.import_options.selected_tag_ids ?? [])
    setMatches([])
    setError('')
    setLoading(false)
    if (detail?.status === 'staged' && !detail.review_decision) void matchTags(detail, true, key)
    return () => { session.current.open('') }
    // A background record refresh must not reinitialize the review draft.
  }, [key, matchTags])

  const selectTags = (ids: number[]) => { session.current.edit(); setSelectedTagIds(ids) }
  const rematch = () => { if (detail) void matchTags(detail, false, key) }
  const addSuggestions = () => {
    session.current.edit()
    setSelectedTagIds((prev) => mergeSuggestedTags(prev, matchedTagIds(matches)))
  }
  const appendAlias = async (term: string, tagIds: number[]) => {
    if (!detail || detail.status !== 'staged' || detail.review_decision || savingTag || !tagIds.length) return false
    const intake = detail
    const contextKey = key
    const context = session.current.context()
    const ids = Array.from(new Set(tagIds))
    const savedIds: number[] = []
    setSavingTag(true)
    session.current.edit()
    try {
      // Each append is independently authorized and idempotent; retain successful writes on retry.
      for (const tagId of ids) {
        const saved = await request(`/api/tag/${tagId}/aliases`, {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ alias: term }), expect: 'none', onUnauthorized
        })
        if (!saved) break
        savedIds.push(tagId)
      }
      if (savedIds.length) await onTagsChange()
      if (!session.current.isCurrentContext(context)) return savedIds.length === ids.length
      setSelectedTagIds((prev) => mergeSuggestedTags(prev, savedIds))
      if (savedIds.length) await matchTags(intake, false, contextKey)
      if (!session.current.isCurrentContext(context)) return savedIds.length === ids.length
      if (savedIds.length !== ids.length) {
        setError(savedIds.length ? `已关联 ${savedIds.length} 个标签，其余未完成。已保存的关联不会撤销，可重试。` : '关联未完成，请检查错误信息后重试。')
        return false
      }
      toast('标签关联已保存。', { type: 'success' })
      return true
    } finally { setSavingTag(false) }
  }
  const createTag = async (term: string, name: string, parentId: number | null) => {
    if (!detail || detail.status !== 'staged' || detail.review_decision || savingTag || !name.trim()) return false
    const intake = detail
    const contextKey = key
    const context = session.current.context()
    setSavingTag(true)
    session.current.edit()
    try {
      const saved = await request('/api/tag/add', {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(sourceTagCreatePayload(term, name, parentId)), expect: 'none', onUnauthorized
      })
      if (!saved) return false
      await onTagsChange()
      toast('标签已新建。', { type: 'success' })
      if (!session.current.isCurrentContext(context)) return true
      const updatedMatches = await matchTags(intake, false, contextKey)
      if (!session.current.isCurrentContext(context)) return true
      const id = createdTagId(updatedMatches, name)
      if (id !== null) {
        setSelectedTagIds((prev) => mergeSuggestedTags(prev, [id]))
      } else {
        setError('标签已新建，请从“导入标签”中选择。可以重新检查匹配结果。')
      }
      return true
    } finally { setSavingTag(false) }
  }
  const terms = intakeMatchTerms(detail?.metadata.tags, detail?.status === 'staged' && !detail.review_decision ? artistName : '')
  return { terms, selectedTagIds, selectTags, matches, loading, error, savingTag, rematch, addSuggestions, appendAlias, createTag }
}
