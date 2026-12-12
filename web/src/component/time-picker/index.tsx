import { DialogScopeContext } from '../dialog/scope'
import './style.css'
import { createPortal } from 'react-dom'
import { useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react'
import type { WheelEvent } from 'react'
import type { CSSProperties } from 'react'

export type TimePickerMode = 'date' | 'datetime' | 'time'
type TimePickerStatus = 'normal' | 'disabled' | 'error'

type DatePart = {
  year: number
  month: number
  day: number
}

type DateCell = DatePart & {
  inCurrentMonth: boolean
}

type MonthCursor = {
  year: number
  month: number
}

type MonthData = MonthCursor & {
  id: string
  cells: DateCell[]
}

type TimePart = {
  hour: number
  minute: number
}

type TimePickerProps = {
  mode?: TimePickerMode
  status?: TimePickerStatus
  value?: string
  onChange?: (nextValue: string) => void
  placeholder?: string
  leftText?: string
  rightText?: string
  disabled?: boolean
  readOnly?: boolean
}

const WEEKDAY_LABELS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat']

const HOUR_OPTIONS = Array.from({ length: 24 }, (_, index) => index)
const MINUTE_OPTIONS = Array.from({ length: 60 }, (_, index) => index)
const TIME_ITEM_HEIGHT = 32
const TIME_ITEM_GAP = 4
const preferredScroll = (behavior: ScrollBehavior): ScrollBehavior =>
  window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : behavior

const TIME_ITEM_STRIDE = TIME_ITEM_HEIGHT + TIME_ITEM_GAP
const TIME_VISIBLE_ROWS = 5
const TIME_SPACER_COUNT = Math.floor(TIME_VISIBLE_ROWS / 2)

const pad2 = (value: number) => String(value).padStart(2, '0')

const toDatePart = (date: Date): DatePart => ({
  year: date.getFullYear(),
  month: date.getMonth() + 1,
  day: date.getDate(),
})

const parseDatePart = (value: string): DatePart | null => {
  const match = value.match(/^(\d{4})-(\d{2})-(\d{2})$/)
  if (!match) return null
  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  if (!Number.isInteger(year) || !Number.isInteger(month) || !Number.isInteger(day)) return null
  if (month < 1 || month > 12) return null
  const maxDay = new Date(year, month, 0).getDate()
  if (day < 1 || day > maxDay) return null
  return { year, month, day }
}

const parseTimePart = (value: string): TimePart | null => {
  const match = value.match(/^(\d{2}):(\d{2})$/)
  if (!match) return null
  const hour = Number(match[1])
  const minute = Number(match[2])
  if (!Number.isInteger(hour) || !Number.isInteger(minute)) return null
  if (hour < 0 || hour > 23 || minute < 0 || minute > 59) return null
  return { hour, minute }
}

const parseValue = (mode: TimePickerMode, value: string): { date: DatePart | null; time: TimePart | null } => {
  if (!value.trim()) return { date: null, time: null }

  if (mode === 'date') {
    return { date: parseDatePart(value), time: null }
  }

  if (mode === 'time') {
    return { date: null, time: parseTimePart(value) }
  }

  const match = value.match(/^(\d{4}-\d{2}-\d{2})\s+(\d{2}:\d{2})$/)
  if (!match) return { date: null, time: null }

  return {
    date: parseDatePart(match[1]),
    time: parseTimePart(match[2]),
  }
}

const formatDate = (date: DatePart) => `${date.year}-${pad2(date.month)}-${pad2(date.day)}`
const formatTime = (time: TimePart) => `${pad2(time.hour)}:${pad2(time.minute)}`

const monthId = (cursor: MonthCursor) => `${cursor.year}-${pad2(cursor.month)}`

const buildMonthCells = (cursor: MonthCursor): DateCell[] => {
  const firstDayOfMonth = new Date(cursor.year, cursor.month - 1, 1)
  const firstWeekday = firstDayOfMonth.getDay()
  const gridStart = new Date(cursor.year, cursor.month - 1, 1 - firstWeekday)
  const daysInMonth = new Date(cursor.year, cursor.month, 0).getDate()
  const totalCells = Math.ceil((firstWeekday + daysInMonth) / 7) * 7
  const cells: DateCell[] = []

  for (let index = 0; index < totalCells; index += 1) {
    const current = new Date(gridStart.getFullYear(), gridStart.getMonth(), gridStart.getDate() + index)
    cells.push({
      year: current.getFullYear(),
      month: current.getMonth() + 1,
      day: current.getDate(),
      inCurrentMonth: current.getFullYear() === cursor.year && current.getMonth() + 1 === cursor.month,
    })
  }

  return cells
}

const TimePicker = ({
  mode = 'date',
  status = 'normal',
  value = '',
  onChange,
  placeholder,
  leftText,
  rightText,
  disabled,
  readOnly,
}: TimePickerProps) => {
  const dialogOwner = useContext(DialogScopeContext)
  const [open, setOpen] = useState(false)
  const wrapperRef = useRef<HTMLDivElement | null>(null)
  const panelRef = useRef<HTMLDivElement | null>(null)
  const wheelBufferRef = useRef(0)
  const monthViewportRef = useRef<HTMLDivElement | null>(null)
  const monthRefMap = useRef<Record<string, HTMLDivElement | null>>({})
  const scrollEndTimerRef = useRef<number | null>(null)
  const autoScrollingRef = useRef(false)
  const hourViewportRef = useRef<HTMLDivElement | null>(null)
  const minuteViewportRef = useRef<HTMLDivElement | null>(null)
  const hourScrollTimerRef = useRef<number | null>(null)
  const minuteScrollTimerRef = useRef<number | null>(null)
  const [panelStyle, setPanelStyle] = useState<CSSProperties>({})

  const isDisabled = status === 'disabled' || disabled || readOnly

  const parsed = useMemo(() => parseValue(mode, value), [mode, value])
  const today = useMemo(() => toDatePart(new Date()), [])

  const [activeMonth, setActiveMonth] = useState<MonthCursor>(() =>
    parsed.date ? { year: parsed.date.year, month: parsed.date.month } : { year: today.year, month: today.month }
  )
  const [displayYear, setDisplayYear] = useState(() => (parsed.date ? parsed.date.year : today.year))

  useEffect(() => {
    if (!open) return
    const focusDate = parsed.date ?? today
    setActiveMonth({ year: focusDate.year, month: focusDate.month })
    setDisplayYear(focusDate.year)
  }, [open, parsed.date, today])

  useEffect(() => {
    if (!open) return

    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target
      if (!(target instanceof Node)) return
      if (wrapperRef.current?.contains(target)) return
      if (panelRef.current?.contains(target)) return
      setOpen(false)
    }

    const handleEscape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      event.preventDefault()
      event.stopImmediatePropagation()
      setOpen(false)
      wrapperRef.current?.querySelector<HTMLButtonElement>('.time-picker__trigger')?.focus()
    }

    document.addEventListener('mousedown', handlePointerDown)
    document.addEventListener('keydown', handleEscape, true)
    return () => {
      document.removeEventListener('mousedown', handlePointerDown)
      document.removeEventListener('keydown', handleEscape, true)
    }
  }, [open])

  const updatePanelPosition = useCallback(() => {
    const wrapper = wrapperRef.current
    if (!wrapper) return

    const rect = wrapper.getBoundingClientRect()
    const gap = 8
    const viewportPadding = 12
    const availableBelow = window.innerHeight - rect.bottom - gap - viewportPadding
    const availableAbove = rect.top - gap - viewportPadding
    const shouldOpenAbove = availableBelow < 240 && availableAbove > availableBelow
    const availableHeight = shouldOpenAbove ? availableAbove : availableBelow
    const maxHeight = Math.max(220, Math.min(520, availableHeight))

    setPanelStyle({
      position: 'fixed',
      left: rect.left,
      top: shouldOpenAbove ? rect.top - gap - maxHeight : rect.bottom + gap,
      width: rect.width,
      maxHeight,
      marginTop: 0,
      zIndex: 1200,
    })
  }, [])

  useEffect(() => {
    if (!open) return

    updatePanelPosition()
    window.addEventListener('resize', updatePanelPosition)
    window.addEventListener('scroll', updatePanelPosition, true)

    return () => {
      window.removeEventListener('resize', updatePanelPosition)
      window.removeEventListener('scroll', updatePanelPosition, true)
    }
  }, [open, updatePanelPosition])

  const resolvedPlaceholder = placeholder ?? (mode === 'date' ? 'YYYY-MM-DD' : mode === 'datetime' ? 'YYYY-MM-DD HH:mm' : 'HH:mm')

  const emitDate = (date: DatePart) => {
    onChange?.(formatDate(date))
  }

  const emitTime = (time: TimePart) => {
    onChange?.(formatTime(time))
  }

  const emitDateTime = (nextDate: DatePart | null, nextTime: TimePart | null) => {
    if (!nextDate || !nextTime) {
      onChange?.('')
      return
    }
    onChange?.(`${formatDate(nextDate)} ${formatTime(nextTime)}`)
  }

  const months = useMemo<MonthData[]>(
    () =>
      Array.from({ length: 12 }, (_, index) => {
        const cursor = { year: displayYear, month: index + 1 }
        return {
          ...cursor,
          id: monthId(cursor),
          cells: buildMonthCells(cursor),
        }
      }),
    [displayYear]
  )

  const clampedActiveMonth = activeMonth.year === displayYear ? activeMonth.month : 1
  const activeMonthId = monthId({ year: displayYear, month: clampedActiveMonth })

  const scrollToMonth = (targetId: string, behavior: ScrollBehavior) => {
    const viewport = monthViewportRef.current
    const target = monthRefMap.current[targetId]
    if (!viewport || !target) return
    autoScrollingRef.current = true
    const motion = preferredScroll(behavior)
    viewport.scrollTo({ top: target.offsetTop, behavior: motion })
    window.setTimeout(() => {
      autoScrollingRef.current = false
    }, motion === 'smooth' ? 280 : 0)
  }

  useEffect(() => {
    if (!open || mode === 'time') return
    scrollToMonth(activeMonthId, 'auto')
  }, [activeMonthId, displayYear, mode, open])

  useEffect(() => {
    return () => {
      if (scrollEndTimerRef.current) {
        window.clearTimeout(scrollEndTimerRef.current)
      }
      if (hourScrollTimerRef.current) {
        window.clearTimeout(hourScrollTimerRef.current)
      }
      if (minuteScrollTimerRef.current) {
        window.clearTimeout(minuteScrollTimerRef.current)
      }
    }
  }, [])

  const selectedTime = parsed.time ?? { hour: 0, minute: 0 }

  const selectDate = (nextDate: DatePart) => {
    if (mode === 'date') {
      emitDate(nextDate)
      setOpen(false)
      return
    }

    emitDateTime(nextDate, parsed.time ?? { hour: 0, minute: 0 })
  }

  const selectHour = (hour: number) => {
    if (mode === 'time') {
      emitTime({ hour, minute: selectedTime.minute })
      return
    }

    emitDateTime(parsed.date ?? today, { hour, minute: selectedTime.minute })
  }

  const selectMinute = (minute: number) => {
    if (mode === 'time') {
      emitTime({ hour: selectedTime.hour, minute })
      return
    }

    emitDateTime(parsed.date ?? today, { hour: selectedTime.hour, minute })
  }

  const clearValue = () => {
    onChange?.('')
  }

  const scrollToTime = (type: 'hour' | 'minute', value: number, behavior: ScrollBehavior) => {
    const viewport = type === 'hour' ? hourViewportRef.current : minuteViewportRef.current
    if (!viewport) return
    viewport.scrollTo({
      top: value * TIME_ITEM_STRIDE,
      behavior: preferredScroll(behavior),
    })
  }

  useEffect(() => {
    if (!open || mode === 'date') return
    scrollToTime('hour', selectedTime.hour, 'auto')
    scrollToTime('minute', selectedTime.minute, 'auto')
  }, [mode, open, selectedTime.hour, selectedTime.minute])

  const handleCalendarWheel = (event: WheelEvent<HTMLElement>) => {
    event.preventDefault()
    if (autoScrollingRef.current) return
    wheelBufferRef.current += event.deltaY

    const threshold = 36
    if (wheelBufferRef.current >= threshold) {
      wheelBufferRef.current = 0
      scrollMonthBy(1)
      return
    }

    if (wheelBufferRef.current <= -threshold) {
      wheelBufferRef.current = 0
      scrollMonthBy(-1)
    }
  }

  const handleCalendarScroll = () => {
    if (scrollEndTimerRef.current) {
      window.clearTimeout(scrollEndTimerRef.current)
    }

    scrollEndTimerRef.current = window.setTimeout(() => {
      const viewport = monthViewportRef.current
      if (!viewport) return

      let nearest: MonthData | null = null
      let nearestDistance = Number.POSITIVE_INFINITY

      for (const month of months) {
        const element = monthRefMap.current[month.id]
        if (!element) continue
        const distance = Math.abs(element.offsetTop - viewport.scrollTop)
        if (distance < nearestDistance) {
          nearestDistance = distance
          nearest = month
        }
      }

      if (!nearest) return
      setActiveMonth({ year: nearest.year, month: nearest.month })
    }, 120)
  }

  const handleTimeScroll = (type: 'hour' | 'minute') => {
    const viewport = type === 'hour' ? hourViewportRef.current : minuteViewportRef.current
    const timerRef = type === 'hour' ? hourScrollTimerRef : minuteScrollTimerRef
    if (!viewport) return

    if (timerRef.current) {
      window.clearTimeout(timerRef.current)
    }

    timerRef.current = window.setTimeout(() => {
      const maxValue = type === 'hour' ? 23 : 59
      const raw = Math.round(viewport.scrollTop / TIME_ITEM_STRIDE)
      const nextValue = Math.max(0, Math.min(maxValue, raw))
      scrollToTime(type, nextValue, 'smooth')
      if (type === 'hour') {
        selectHour(nextValue)
      } else {
        selectMinute(nextValue)
      }
    }, 90)
  }

  const scrollMonthBy = (delta: number) => {
    const baseMonth = activeMonth.year === displayYear ? activeMonth.month : clampedActiveMonth
    const nextMonth = Math.min(12, Math.max(1, baseMonth + delta))
    if (nextMonth === baseMonth) return
    scrollToMonth(monthId({ year: displayYear, month: nextMonth }), 'smooth')
  }

  const changeYearBy = (delta: number) => {
    const nextYear = displayYear + delta
    setDisplayYear(nextYear)
    setActiveMonth((prev) => ({ year: nextYear, month: prev.month }))
  }

  const panel = open ? createPortal(
    <div
      ref={panelRef}
      data-dialog-owner={dialogOwner ?? undefined}
      className="time-picker__panel"
      role="dialog"
      aria-label="Time picker"
      style={panelStyle}
    >
      <div className={`time-picker__panel-body ${mode === 'datetime' ? 'time-picker__panel-body--datetime' : ''}`}>
        {mode !== 'time' ? (
          <section className="time-picker__calendar" onWheel={handleCalendarWheel}>
            <div className="time-picker__calendar-year-head">
              <button type="button" className="time-picker__year-btn" onClick={() => changeYearBy(-1)}>
                上一年
              </button>
              <span className="time-picker__year-label">{displayYear}</span>
              <button type="button" className="time-picker__year-btn" onClick={() => changeYearBy(1)}>
                下一年
              </button>
            </div>
            <div className="time-picker__weekday-row">
              {WEEKDAY_LABELS.map((label) => (
                <span key={`fixed-${label}`} className="time-picker__weekday">
                  {label}
                </span>
              ))}
            </div>
            <div
              className="time-picker__months-viewport"
              ref={monthViewportRef}
              onScroll={handleCalendarScroll}
            >
              {months.map((month) => (
                <div
                  key={month.id}
                  className="time-picker__month-section"
                  ref={(element) => {
                    monthRefMap.current[month.id] = element
                  }}
                >
                  <div className="time-picker__days">
                    {month.cells.map((date) => {
                      const isActive =
                        parsed.date?.year === date.year && parsed.date.month === date.month && parsed.date.day === date.day
                      const isToday =
                        today.year === date.year && today.month === date.month && today.day === date.day
                      return (
                        <button
                          key={`${month.id}-${date.year}-${date.month}-${date.day}`}
                          type="button"
                          className={`time-picker__day ${isActive ? 'time-picker__day--active' : ''} ${isToday ? 'time-picker__day--today' : ''} ${date.inCurrentMonth ? '' : 'time-picker__day--muted'} ${date.day === 1 && date.inCurrentMonth ? 'time-picker__day--month-start' : ''}`}
                          onClick={() => {
                            selectDate(date)
                            if (!date.inCurrentMonth && date.year === displayYear) {
                              setActiveMonth({ year: date.year, month: date.month })
                            }
                          }}
                        >
                          {date.day === 1 && date.inCurrentMonth ? `${date.month}月` : date.day}
                        </button>
                      )
                    })}
                  </div>
                </div>
              ))}
            </div>
          </section>
        ) : null}

        {mode !== 'date' ? (
          <section className={`time-picker__time ${mode === 'datetime' ? 'time-picker__time--side' : 'time-picker__time--solo'}`}>
            <div className="time-picker__time-group">
              <p className="time-picker__time-label">Hour</p>
              <div className="time-picker__time-wheel">
                <div
                  className="time-picker__time-list"
                  role="listbox"
                  aria-label="Hour"
                  ref={hourViewportRef}
                  onScroll={() => handleTimeScroll('hour')}
                >
                  {Array.from({ length: TIME_SPACER_COUNT }, (_, index) => (
                    <span key={`hour-space-top-${index}`} className="time-picker__time-spacer" aria-hidden="true" />
                  ))}
                  {HOUR_OPTIONS.map((hour) => (
                    <button
                      key={hour}
                      type="button"
                      className={`time-picker__time-item ${selectedTime.hour === hour ? 'time-picker__time-item--active' : ''}`}
                      onClick={() => {
                        selectHour(hour)
                        scrollToTime('hour', hour, 'smooth')
                      }}
                    >
                      {pad2(hour)}
                    </button>
                  ))}
                  {Array.from({ length: TIME_SPACER_COUNT }, (_, index) => (
                    <span key={`hour-space-bottom-${index}`} className="time-picker__time-spacer" aria-hidden="true" />
                  ))}
                </div>
                <span className="time-picker__time-focus" aria-hidden="true" />
              </div>
            </div>
            <div className="time-picker__time-group">
              <p className="time-picker__time-label">Minute</p>
              <div className="time-picker__time-wheel">
                <div
                  className="time-picker__time-list"
                  role="listbox"
                  aria-label="Minute"
                  ref={minuteViewportRef}
                  onScroll={() => handleTimeScroll('minute')}
                >
                  {Array.from({ length: TIME_SPACER_COUNT }, (_, index) => (
                    <span key={`minute-space-top-${index}`} className="time-picker__time-spacer" aria-hidden="true" />
                  ))}
                  {MINUTE_OPTIONS.map((minute) => (
                    <button
                      key={minute}
                      type="button"
                      className={`time-picker__time-item ${selectedTime.minute === minute ? 'time-picker__time-item--active' : ''}`}
                      onClick={() => {
                        selectMinute(minute)
                        scrollToTime('minute', minute, 'smooth')
                      }}
                    >
                      {pad2(minute)}
                    </button>
                  ))}
                  {Array.from({ length: TIME_SPACER_COUNT }, (_, index) => (
                    <span key={`minute-space-bottom-${index}`} className="time-picker__time-spacer" aria-hidden="true" />
                  ))}
                </div>
                <span className="time-picker__time-focus" aria-hidden="true" />
              </div>
            </div>
          </section>
        ) : null}
      </div>

      <div className="time-picker__footer">
        <button type="button" className="time-picker__footer-btn" onClick={clearValue}>
          Clear
        </button>
        <button type="button" className="time-picker__footer-btn time-picker__footer-btn--primary" onClick={() => setOpen(false)}>
          Done
        </button>
      </div>
    </div>,
    document.body
  ) : null

  return (
    <div className="time-picker" ref={wrapperRef}>
      <label className={`time-picker__field time-picker__field--${isDisabled ? 'disabled' : status}`}>
        <span className="time-picker__inner">
          {leftText ? <span className="time-picker__addon">{leftText}</span> : null}
          <input
            className="time-picker__control"
            type="text"
            value={value}
            placeholder={resolvedPlaceholder}
            readOnly
            disabled={isDisabled}
            onClick={() => {
              if (!isDisabled) setOpen(true)
            }}
            aria-invalid={status === 'error'}
          />
          <button
            type="button"
            className="time-picker__trigger"
            onClick={() => {
              if (!isDisabled) setOpen((prev) => !prev)
            }}
            disabled={isDisabled}
            aria-label="Toggle time picker panel"
          >
            {rightText ?? 'Pick'}
          </button>
        </span>
        <span className="time-picker__line" aria-hidden="true" />
      </label>

      {panel}
    </div>
  )
}

export default TimePicker
