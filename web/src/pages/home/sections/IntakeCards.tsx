import Button from '../../../component/button'
import type { IntakeTask } from '../types'
import { intakeTitle } from '../intakeHistory'
import './IntakeCards.css'

type PendingProps = {
  items: IntakeTask[]
  busy: boolean
  formatTime: (timestamp?: number | null) => string
  onReview: (id: number) => void
}

const CardError = ({ message, label }: { message?: string | null; label: string }) => message ? (
  <details className="home__subscription-card-error">
    <summary>{label} · 查看详情</summary>
    <p>{message}</p>
  </details>
) : null

export function IntakePendingCards({ items, busy, formatTime, onReview }: PendingProps) {
  return <div className="home__subscription-cards" aria-label="待确认作品">
    <div className="home__subscription-card-grid">
      {items.map((intake) => {
        const artist = intake.author_name || '来源名称待获取'
        return <article key={intake.id} className="home__subscription-card">
          <div className="home__subscription-card-heading">
            <h4>{intakeTitle(intake)}</h4>
            <span className="home__intake-status">待确认</span>
          </div>
          <div className="home__subscription-card-content">
            <p className="home__subscription-card-secondary">{intake.provider === 'pixiv' ? 'Pixiv' : intake.provider} · {artist}</p>
            <dl className="home__subscription-card-facts">
              <div><dt>图片</dt><dd>{intake.media_count ?? intake.media.length} 张</dd></div>
              <div><dt>发布</dt><dd>{formatTime(intake.source_published_at)}</dd></div>
              <div><dt>爬取时间</dt><dd>{formatTime(intake.fetched_at)}</dd></div>
            </dl>
            <CardError message={intake.error} label="处理异常" />
          </div>
          <footer className="home__subscription-card-actions">
            <a className="home__subscription-source-link" href={intake.source_url} target="_blank" rel="noreferrer"
              aria-label={`查看「${intakeTitle(intake)}」的来源作品`}>来源作品 <span aria-hidden="true">↗</span></a>
            <Button variant="primary" disabled={busy} onClick={() => onReview(intake.id)}>确认内容</Button>
          </footer>
        </article>
      })}
    </div>
  </div>
}
