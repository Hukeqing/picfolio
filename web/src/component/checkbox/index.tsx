import { useEffect, useRef, useState } from 'react'
import type { InputHTMLAttributes, ReactNode } from 'react'
import './style.css'

type CheckboxProps = Omit<InputHTMLAttributes<HTMLInputElement>, 'type' | 'checked' | 'defaultChecked' | 'onChange' | 'children' | 'className'> & {
  indeterminate?: boolean
  checked: boolean
  onChange: (checked: boolean) => void
  label?: ReactNode
  className?: string
}

export default function Checkbox({ checked, onChange, label, className = '', disabled = false, indeterminate = false, ...inputProps }: CheckboxProps) {
  const inputRef = useRef<HTMLInputElement>(null)
  useEffect(() => { if (inputRef.current) inputRef.current.indeterminate = indeterminate }, [indeterminate])
  const [animated, setAnimated] = useState(false)
  return <label data-animated={animated || undefined} className={`k-checkbox${disabled ? ' k-checkbox--disabled' : ''} ${className}`.trim()}>
    <input ref={inputRef} {...inputProps} className="k-checkbox__input" type="checkbox" checked={checked} disabled={disabled}
      onChange={(event) => { if (!disabled) { setAnimated(true); onChange(event.target.checked) } }} />
    <span className="k-checkbox__indicator" aria-hidden="true">
      <svg viewBox="0 0 20 20" fill="none"><path d={indeterminate ? "M5 10h10" : "m5 10 3.2 3.2L15 6.5"} pathLength="1" /></svg>
    </span>
    {label != null ? <span className="k-checkbox__label">{label}</span> : null}
  </label>
}
