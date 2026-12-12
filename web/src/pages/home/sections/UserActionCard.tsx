import Button from '../../../component/button'

type IconName = 'name' | 'password' | 'reset' | 'role' | 'add'
const icons: Record<IconName, JSX.Element> = {
  name: <><circle cx="9" cy="8" r="3" /><path d="M3.5 19a5.5 5.5 0 0 1 9.5-3.8M15 18l4.5-4.5 1.5 1.5-4.5 4.5-2 .5.5-2Z" /></>,
  password: <><rect x="5" y="10" width="14" height="10" rx="2" /><path d="M8 10V7a4 4 0 0 1 8 0v3m-4 4v2" /></>,
  reset: <><path d="M20 8a8 8 0 1 0 1 6M20 3v5h-5" /><path d="M12 10v3l2 1" /></>,
  role: <><path d="M12 3 5 6v5c0 4.5 2.6 7.6 7 10 4.4-2.4 7-5.5 7-10V6l-7-3Z" /><path d="m9 12 2 2 4-4" /></>,
  add: <><circle cx="9" cy="8" r="3" /><path d="M3 19a6 6 0 0 1 12 0m3-10v6m-3-3h6" /></>
}

type Props = { icon: IconName; label: string; buttonLabel: string; disabled?: boolean; onClick: () => void }
export default function UserActionCard({ icon, label, buttonLabel, disabled, onClick }: Props) {
  return <section className={`user-action${disabled ? ' is-disabled' : ''}`}>
    <span className="user-action__icon" aria-hidden="true"><svg viewBox="0 0 24 24" fill="none">{icons[icon]}</svg></span>
    <span className="user-action__label">{label}</span>
    <Button variant="neutral" disabled={disabled} aria-label={label} onClick={onClick}>{buttonLabel}</Button>
  </section>
}
