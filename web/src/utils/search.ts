import { pinyin } from 'pinyin-pro'

export const normalizeSearchText = (value: string): string =>
  value.normalize('NFC').toLowerCase().replace(/\s+/g, '').replace(/ü|u:/g, 'v')

const getPinyinVariants = (value: string): string[] => {
  const variants = new Set([value])
  if (/[aeio]ng$/.test(value)) variants.add(value.slice(0, -1))
  return Array.from(variants)
}

const combinePinyinVariants = (groups: string[][]): string[] => groups.reduce<string[]>((result, group) => {
  if (result.length === 0) return group
  return result.flatMap((prefix) => group.map((part) => `${prefix}${part}`))
}, [])

const toPinyinParts = (value: string): string[] => {
  const pinyinParts = pinyin(value, { toneType: 'none', type: 'array' })
    .map((part) => normalizeSearchText(part))
    .filter(Boolean)
  const fullGroups = pinyinParts.map(getPinyinVariants)
  const initials = pinyinParts.map((part) => part[0]).filter(Boolean)

  return [...combinePinyinVariants(fullGroups), initials.join('')].filter(Boolean)
}

export const buildSearchTexts = (values: string[]): string[] => {
  const texts = new Set<string>()

  values.forEach((value) => {
    const normalized = normalizeSearchText(value)
    if (normalized) texts.add(normalized)
    toPinyinParts(value).forEach((part) => texts.add(part))
  })

  return Array.from(texts)
}

export const matchesSearchKeyword = (values: string[], keyword: string): boolean => {
  const normalizedKeyword = normalizeSearchText(keyword)
  if (!normalizedKeyword) return true
  return buildSearchTexts(values).some((text) => text.includes(normalizedKeyword))
}
