import type { InputHTMLAttributes, ReactNode } from 'react'
import './style.css'

type SwitchProps = Omit<InputHTMLAttributes<HTMLInputElement>, 'type' | 'role' | 'checked' | 'defaultChecked' | 'onChange' | 'children' | 'className'> & {
  checked: boolean
  onChange: (checked: boolean) => void
  label?: ReactNode
  className?: string
}

export default function Switch({ checked, onChange, label, className = '', disabled = false, ...inputProps }: SwitchProps) {
  return <label className={`k-switch${disabled ? ' k-switch--disabled' : ''} ${className}`.trim()}>
    <input {...inputProps} className="k-switch__input" type="checkbox" role="switch" checked={checked} disabled={disabled}
      onChange={(event) => { if (!disabled) onChange(event.target.checked) }} />
    <span className="k-switch__track" aria-hidden="true"><span className="k-switch__thumb" /></span>
    {label != null ? <span className="k-switch__label">{label}</span> : null}
  </label>
}
