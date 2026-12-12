import { useEffect, useMemo, useState } from 'react'
import request from '../../../utils/request'

export type ActivityDay = { date: string; label: string; start: number }

export function usePictureActivity() {
  const days = useMemo(() => {
    const today = new Date()
    const first = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 364)
    return Array.from({ length: 366 }, (_, index): ActivityDay => {
      const date = new Date(first.getFullYear(), first.getMonth(), first.getDate() + index)
      const key = [date.getFullYear(), String(date.getMonth() + 1).padStart(2, '0'), String(date.getDate()).padStart(2, '0')].join('-')
      return { date: key, label: `${date.getFullYear()}年${date.getMonth() + 1}月${date.getDate()}日`, start: Math.floor(date.getTime() / 1000) }
    })
  }, [])
  const [counts, setCounts] = useState<number[] | null>(null)
  const [loading, setLoading] = useState(true)
  const [failed, setFailed] = useState(false)
  const [version, setVersion] = useState(0)

  useEffect(() => {
    let active = true
    setLoading(true)
    setFailed(false)
    void request<number[]>('/api/item/daily-added', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ boundaries: days.map(day => day.start) }),
      validate: data => Array.isArray(data) && data.length === days.length - 1 && data.every(value => Number.isInteger(value) && value >= 0)
    }).then(result => {
      if (!active) return
      setCounts(result)
      setFailed(!result)
      setLoading(false)
    })
    return () => { active = false }
  }, [days, version])
  return { days: days.slice(0, -1), counts, loading, failed, retry: () => setVersion(value => value + 1) }
}
