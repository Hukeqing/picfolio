import './style.css'

type LogoProps = {
  compact?: boolean
}

const Logo = ({ compact = false }: LogoProps) => (
  <div className={`brand-logo ${compact ? 'brand-logo--compact' : ''}`} aria-label="拾绘 Picfolio">
    <img className="brand-logo__image" src="/picfolio-logo.png" alt="拾绘 Picfolio" />
  </div>
)

export default Logo
