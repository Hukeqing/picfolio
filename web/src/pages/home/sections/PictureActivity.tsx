import { useRef, useState } from 'react'
import Button from '../../../component/button'
import Loading from '../../../component/loading'
import { usePictureActivity } from '../hooks/usePictureActivity'

const intensity = (count: number) => count === 0 ? 0 : count < 5 ? 1 : count < 15 ? 2 : count < 30 ? 3 : 4

export default function PictureActivity() {
  const { days, counts, loading, failed, retry } = usePictureActivity()
  const [active, setActive] = useState(days.length - 1)
  const refs = useRef<Array<HTMLButtonElement | null>>([])
  const firstDate = new Date(days[0].start * 1000)
  const offset = firstDate.getDay()
  const weeks = Math.ceil((offset + days.length) / 7)
  const months = days.map((day, index) => ({ day, index, date: new Date(day.start * 1000) }))
    .filter(({ date }) => date.getDate() === 1)
  const total = counts?.reduce((sum, count) => sum + count, 0) ?? 0
  const activeText = counts ? `${days[active].label} · 新增 ${counts[active]} 张` : ''

  return <section className="user-activity" aria-labelledby="user-activity-title">
    <div className="user-activity__header"><h3 id="user-activity-title">图片入库</h3>{counts ? <span>最近一年 {total} 张</span> : null}</div>
    {loading ? <Loading message="正在加载图片入库记录" variant="inline" /> : failed || !counts ? <div className="user-activity__error"><span>入库记录加载失败</span><Button variant="neutral" onClick={retry}>重试</Button></div> : <>
      <div className="user-activity__scroll">
        <div className="user-activity__calendar">
          <div className="user-activity__months" style={{ gridTemplateColumns: `repeat(${weeks}, minmax(11px, 1fr))` }} aria-hidden="true">
            {months.map(({ day, index, date }) => <span key={day.date} style={{ gridColumn: Math.floor((offset + index) / 7) + 1 }}>{date.getMonth() + 1}月</span>)}
          </div>
          <div className="user-activity__grid" style={{ gridTemplateColumns: `repeat(${weeks}, minmax(11px, 1fr))` }} role="group" aria-label="最近一年每日新增图片数量，使用方向键浏览日期">
            {Array.from({ length: offset }, (_, index) => <span className="user-activity__blank" key={`blank-${index}`} />)}
            {days.map((day, index) => <button key={day.date} ref={element => { refs.current[index] = element }} type="button"
              className={`user-activity__day user-activity__day--${intensity(counts[index])}`}
              title={`${day.label}：新增 ${counts[index]} 张`} aria-label={`${day.label}，新增 ${counts[index]} 张图片`}
              tabIndex={active === index ? 0 : -1} onFocus={() => setActive(index)} onMouseEnter={() => setActive(index)}
              onKeyDown={event => { const step = ({ ArrowUp: -1, ArrowDown: 1, ArrowLeft: -7, ArrowRight: 7 } as Record<string, number>)[event.key]; if (step === undefined) return; event.preventDefault(); const next = Math.max(0, Math.min(days.length - 1, index + step)); setActive(next); refs.current[next]?.focus() }} />)}
          </div>
        </div>
      </div>
      <div className="user-activity__footer"><span aria-live="polite">{activeText}</span><div className="user-activity__legend" aria-label="颜色越深，新增图片越多"><span>少</span>{[0, 1, 2, 3, 4].map(level => <i key={level} className={`user-activity__day--${level}`} />)}<span>多</span></div></div>
      <p className="user-activity__note">按本地日期统计全库当前图片；历史数据以原创建时间估算。</p>
    </>}
  </section>
}
