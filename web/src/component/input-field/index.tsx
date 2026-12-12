import './style.css'
import { useId, useMemo, useState } from 'react'
import type { ChangeEventHandler, KeyboardEventHandler, ClipboardEventHandler } from 'react'
import type { HTMLInputTypeAttribute } from 'react'

type InputStatus = 'normal' | 'disabled' | 'error'
type ValidatorResult = boolean | string | null | undefined
type Validator = (value: string) => ValidatorResult

type InputFieldProps = {
  status?: InputStatus
  type?: HTMLInputTypeAttribute
  placeholder?: string
  value?: string
  onChange?: ChangeEventHandler<HTMLInputElement>
  onKeyDown?: KeyboardEventHandler<HTMLInputElement>
  onPaste?: ClipboardEventHandler<HTMLInputElement>
  leftText?: string
  rightText?: string
  readOnly?: boolean
  disabled?: boolean
  autoComplete?: string
  ariaLabel?: string
  validator?: Validator
}

const InputField = ({
  status = 'normal',
  type = 'text',
  placeholder = 'Please input',
  value,
  onChange,
  onKeyDown,
  onPaste,
  leftText,
  rightText,
  readOnly,
  disabled,
  autoComplete,
  ariaLabel,
  validator,
}: InputFieldProps) => {
  const [validationMessage, setValidationMessage] = useState<string>('')
  const isDisabled = status === 'disabled' || Boolean(disabled)
  const messageId = useId()
  const hasValidationError = validationMessage.length > 0
  const inputStatus = useMemo<InputStatus>(() => {
    if (isDisabled) return 'disabled'
    if (status === 'error' || hasValidationError) return 'error'
    return 'normal'
  }, [hasValidationError, isDisabled, status])

  const runValidation = (nextValue: string) => {
    if (!validator || isDisabled || readOnly) {
      setValidationMessage('')
      return
    }

    const result = validator(nextValue)
    if (result === true || result == null) {
      setValidationMessage('')
      return
    }

    if (typeof result === 'string') {
      setValidationMessage(result)
      return
    }

    setValidationMessage('Invalid input')
  }

  const handleChange: ChangeEventHandler<HTMLInputElement> = (event) => {
    runValidation(event.target.value)
    onChange?.(event)
  }

  return (
    <label className={`input-field input-field--${inputStatus}`}>
      <span className="input-field__inner">
        {leftText ? <span className="input-field__addon">{leftText}</span> : null}
        <input
          className="input-field__control"
          type={type}
          placeholder={placeholder}
          value={value}
          onChange={handleChange}
          onKeyDown={onKeyDown}
          onPaste={onPaste}
          disabled={isDisabled}
          readOnly={readOnly}
          autoComplete={autoComplete}
          aria-label={ariaLabel}
          aria-describedby={hasValidationError ? messageId : undefined}
          aria-invalid={inputStatus === 'error'}
        />
        {rightText ? <span className="input-field__addon">{rightText}</span> : null}
      </span>
      <span className="input-field__line" aria-hidden="true" />
      {hasValidationError ? <span id={messageId} className="input-field__message">{validationMessage}</span> : null}
    </label>
  )
}

export default InputField
