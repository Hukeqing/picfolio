import './style.css'
import type { ButtonHTMLAttributes, ReactNode } from 'react'
import type { MouseEventHandler } from 'react'

type ButtonVariant = 'primary' | 'danger' | 'neutral' | 'success'
type ButtonStatus = 'normal' | 'loading' | 'disabled'

type ButtonProps = {
  children: ReactNode
  variant?: ButtonVariant
  status?: ButtonStatus
} & ButtonHTMLAttributes<HTMLButtonElement>

const Button = ({ children, variant = 'primary', status, className = '', ...props }: ButtonProps) => {
  const { onClick, disabled, ...restProps } = props
  const computedStatus: ButtonStatus = disabled ? 'disabled' : status ?? 'normal'
  const isDisabled = computedStatus === 'disabled' || computedStatus === 'loading'
  const composedClassName = `k-button k-button--${variant} k-button--${computedStatus} ${className}`.trim()
  const handleClick: MouseEventHandler<HTMLButtonElement> = (event) => {
    if (isDisabled) return
    onClick?.(event)
  }

  return (
    <button type="button" className={composedClassName} onClick={handleClick} disabled={isDisabled} {...restProps}>
      {computedStatus === 'loading' ? <span className="k-button__spinner" aria-hidden="true" /> : null}
      <span className="k-button__label">{children}</span>
    </button>
  )
}

export default Button
