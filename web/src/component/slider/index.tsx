import './style.css'
import { useMemo } from 'react'
import type { CSSProperties } from 'react'

type SliderStatus = 'normal' | 'disabled' | 'error'

type SliderProps = {
  value: number
  onChange: (nextValue: number) => void
  min?: number
  max?: number
  step?: number
  status?: SliderStatus
  disabled?: boolean
  leftText?: string
  rightText?: string
  showValue?: boolean
  formatValue?: (value: number) => string
}

const clamp = (value: number, min: number, max: number) => Math.min(Math.max(value, min), max)

const Slider = ({
  value,
  onChange,
  min = 0,
  max = 100,
  step = 1,
  status = 'normal',
  disabled = false,
  leftText,
  rightText,
  showValue = true,
  formatValue
}: SliderProps) => {
  const isDisabled = status === 'disabled' || disabled
  const normalizedValue = clamp(value, min, max)
  const progress = useMemo(() => {
    if (max === min) return 0
    const ratio = (normalizedValue - min) / (max - min)
    return clamp(ratio * 100, 0, 100)
  }, [max, min, normalizedValue])

  const displayValue = formatValue ? formatValue(normalizedValue) : String(normalizedValue)

  return (
    <label className={`slider-field slider-field--${isDisabled ? 'disabled' : status}`}>
      <div className="slider-field__meta">
        {leftText ? <span className="slider-field__label">{leftText}</span> : <span />}
        {showValue ? (
          <span className="slider-field__value">
            {displayValue}
            {rightText ? <span className="slider-field__unit">{rightText}</span> : null}
          </span>
        ) : null}
      </div>
      <input
        className="slider-field__control"
        type="range"
        value={normalizedValue}
        min={min}
        max={max}
        step={step}
        onChange={(event) => onChange(Number(event.target.value))}
        disabled={isDisabled}
        aria-invalid={status === 'error'}
        style={{ '--slider-progress': `${progress}%` } as CSSProperties}
      />
    </label>
  )
}

export default Slider
