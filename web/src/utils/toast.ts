type ToastOptions = {
  duration?: number
  type?: 'info' | 'success' | 'warning' | 'error'
}

type ToastHandle = {
  dismiss: () => void
}

const TOAST_CONTAINER_ID = 'k-toast-container'
const MIN_DURATION = 2000
const MAX_DURATION = 8000
const PER_CHAR = 60

const ensureContainer = () => {
  let container = document.getElementById(TOAST_CONTAINER_ID)
  if (container) return container

  container = document.createElement('div')
  container.id = TOAST_CONTAINER_ID
  container.className = 'k-toast-container'
  document.body.appendChild(container)
  return container
}

const computeDuration = (message: string) => {
  const length = message.trim().length
  const computed = MIN_DURATION + length * PER_CHAR
  return Math.min(MAX_DURATION, Math.max(MIN_DURATION, computed))
}

export const toast = (message: string, options?: ToastOptions): ToastHandle => {
  const container = ensureContainer()
  const toastEl = document.createElement('div')
  const toastType = options?.type ?? 'info'
  toastEl.className = `k-toast k-toast--${toastType}`

  const messageEl = document.createElement('p')
  messageEl.className = 'k-toast__message'
  messageEl.textContent = message

  const closeButton = document.createElement('button')
  closeButton.type = 'button'
  closeButton.className = 'k-toast__close'
  closeButton.setAttribute('aria-label', 'Close notification')
  closeButton.textContent = '×'

  toastEl.appendChild(messageEl)
  toastEl.appendChild(closeButton)
  const slot = document.createElement('div')
  slot.className = 'k-toast-slot'
  const inner = document.createElement('div')
  inner.className = 'k-toast-slot__inner'
  inner.appendChild(toastEl)
  slot.appendChild(inner)
  container.appendChild(slot)

  const lifetime = options?.duration ?? computeDuration(message)

  let closing = false
  const dismiss = () => {
    if (closing) return
    closing = true
    window.clearTimeout(removeTimer)
    slot.inert = true
    slot.classList.add('k-toast-slot--closing')
    const animations = [...slot.getAnimations(), ...toastEl.getAnimations()]
    if (!animations.length) slot.remove()
    else void Promise.allSettled(animations.map((animation) => animation.finished)).then(() => slot.remove())
  }

  closeButton.addEventListener('click', dismiss)
  const removeTimer = window.setTimeout(dismiss, lifetime)

  return { dismiss }
}

export default toast
