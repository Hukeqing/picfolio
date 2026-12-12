import './style.css'

type Props = {
  message: string
  variant?: 'skeleton' | 'inline' | 'centered'
  skeletonCount?: number
}

export default function Loading({ message, variant = 'inline', skeletonCount = 8 }: Props) {
  return <div className={`k-loading k-loading--${variant}`} role="status" aria-live="polite">
    <div className="k-loading__status"><span className="k-loading__spinner" aria-hidden="true" /><span>{message}</span></div>
    {variant === 'skeleton' ? <div className="k-loading__grid" aria-hidden="true">
      {Array.from({ length: skeletonCount }, (_, index) => <div className="k-loading__card" key={index} />)}
    </div> : null}
  </div>
}
