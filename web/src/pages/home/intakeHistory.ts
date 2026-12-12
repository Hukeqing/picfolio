import type { IntakeTask } from './types'

export const intakeTitle = (intake: Pick<IntakeTask, 'id' | 'provider' | 'source_key' | 'metadata'>): string => {
  const title = intake.metadata.title?.trim()
  if (title && title !== intake.source_key) return title
  const source = intake.provider === 'pixiv' ? 'Pixiv 作品' : '来源内容'
  return `${source} #${intake.source_key || intake.id}`
}

export async function loadLatestIntake<T>(sequence: { current: number }, load: () => Promise<T>) {
  const requestId = ++sequence.current
  const result = await load()
  return requestId === sequence.current ? result : null
}
