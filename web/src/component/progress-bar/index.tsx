import './style.css'
import { useMemo } from 'react'

type ProgressStatus = 'normal' | 'success' | 'warning' | 'error'

type ProgressSize = 'sm' | 'md' | 'lg'

type ProgressBarProps = {
  value: number
  max?: number
  status?: ProgressStatus
  size?: ProgressSize
  label?: string
  showValue?: boolean
  formatValue?: (value: number, max: number) => string
}

const clamp = (value: number, min: number, max: number) => Math.min(Math.max(value, min), max)

const ProgressBar = ({
  value,
  max = 100,
  status = 'normal',
  size = 'md',
  label,
  showValue = true,
  formatValue
}: ProgressBarProps) => {
  const safeMax = max <= 0 ? 1 : max
  const normalizedValue = clamp(value, 0, safeMax)
  const percentage = useMemo(() => clamp((normalizedValue / safeMax) * 100, 0, 100), [normalizedValue, safeMax])
  const displayValue = formatValue ? formatValue(normalizedValue, safeMax) : `${Math.round(percentage)}%`

  return (
    <div className={`progress-bar progress-bar--${status} progress-bar--${size}`}>
      <div className="progress-bar__meta">
        {label ? <span className="progress-bar__label">{label}</span> : <span />}
        {showValue ? <span className="progress-bar__value">{displayValue}</span> : null}
      </div>
      <div
        className="progress-bar__track"
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={safeMax}
        aria-valuenow={normalizedValue}
      >
        <div className="progress-bar__fill" style={{ width: `${percentage}%` }} />
      </div>
    </div>
  )
}

export default ProgressBar
