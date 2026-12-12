import { useRef } from 'react'
import type { CSSProperties, KeyboardEvent, ReactNode } from 'react'
import './style.css'

export type RadioOption = {
  key: string
  label: ReactNode
  disabled?: boolean
}

type RadioProps = {
  options: RadioOption[]
  value: string
  onChange: (nextValue: string) => void
  ariaLabel: string
  disabled?: boolean
  className?: string
}

const Radio = ({ options, value, onChange, ariaLabel, disabled = false, className = '' }: RadioProps) => {
  const optionRefs = useRef<Record<string, HTMLButtonElement | null>>({})
  const enabledOptions = options.filter((option) => !disabled && !option.disabled)
  const fallbackFocusableKey = enabledOptions[0]?.key
  const hasSelectedOption = enabledOptions.some((option) => option.key === value)
  const selectedIndex = options.findIndex((option) => option.key === value)
  const radioStyle = {
    '--radio-option-count': Math.max(options.length, 1),
    '--radio-active-offset': `${Math.max(selectedIndex, 0) * 100}%`,
    '--radio-active-opacity': selectedIndex >= 0 ? 1 : 0
  } as CSSProperties

  const selectOption = (option: RadioOption) => {
    if (disabled || option.disabled || option.key === value) return
    onChange(option.key)
  }

  const handleKeyDown = (event: KeyboardEvent<HTMLButtonElement>, option: RadioOption) => {
    if (!enabledOptions.length) return

    let nextIndex: number | null = null
    const currentIndex = enabledOptions.findIndex((item) => item.key === option.key)
    switch (event.key) {
      case 'ArrowRight':
      case 'ArrowDown':
        nextIndex = currentIndex < 0 ? 0 : (currentIndex + 1) % enabledOptions.length
        break
      case 'ArrowLeft':
      case 'ArrowUp':
        nextIndex = currentIndex < 0 ? 0 : (currentIndex - 1 + enabledOptions.length) % enabledOptions.length
        break
      case 'Home':
        nextIndex = 0
        break
      case 'End':
        nextIndex = enabledOptions.length - 1
        break
      default:
        return
    }

    event.preventDefault()
    const nextOption = enabledOptions[nextIndex]
    if (!nextOption) return
    selectOption(nextOption)
    optionRefs.current[nextOption.key]?.focus()
  }

  return (
    <div className={`k-radio ${disabled ? 'k-radio--disabled' : ''} ${className}`.trim()} role="radiogroup" aria-label={ariaLabel} style={radioStyle}>
      <span className="k-radio__indicator" aria-hidden="true" />
      {options.map((option) => {
        const isSelected = value === option.key
        const isDisabled = disabled || Boolean(option.disabled)
        const isFocusable = !isDisabled && (isSelected || !hasSelectedOption && option.key === fallbackFocusableKey)

        return (
          <button
            key={option.key}
            ref={(element) => {
              optionRefs.current[option.key] = element
            }}
            type="button"
            className={`k-radio__option ${isSelected ? 'is-selected' : ''}`}
            role="radio"
            aria-checked={isSelected}
            tabIndex={isFocusable ? 0 : -1}
            disabled={isDisabled}
            onClick={() => selectOption(option)}
            onKeyDown={(event) => handleKeyDown(event, option)}
          >
            {option.label}
          </button>
        )
      })}
    </div>
  )
}

export default Radio
