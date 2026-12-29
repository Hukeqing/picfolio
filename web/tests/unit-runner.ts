import { blankDraft, subscriptionBody, splitAdminIds, singleSelection } from '../src/pages/channels/types.js'
import { getPageEntries, getPagesFromGap } from '../src/component/pagination/pages.js'
import { groupBackgroundTasks, summarizeBackgroundTasks } from '../src/pages/home/backgroundTaskGroups.js'
import { credentialFieldChanges, credentialFieldRow } from '../src/pages/home/credentialFields.js'
import { emptyHistorySelection, historyRowSelected, toggleHistoryRows, historySelectionPayload } from '../src/pages/home/intakeHistorySelection.js'
import { createdTagId } from '../src/pages/home/tagAliasSuggestions.js'
import { markArtistTagOptions } from '../src/pages/home/intakeTagPresentation.js'
import { intakeTitle, loadLatestIntake } from '../src/pages/home/intakeHistory.js'
import { intakeMatchTerms, matchedTagIds, mergeSuggestedTags, TagSuggestionSession, splitPastedAliases, sourceTagCreatePayload, swapTagNameWithAlias } from '../src/pages/home/tagAliasSuggestions.js'
import { matchesSearchKeyword } from '../src/utils/search.js'
import { navigateInternalLink } from '../src/utils/navigation.js'
import {
  applyPictureSelection,
  areFiltersEqual,
  buildMasonryColumnItems,
  buildPictureRowLayouts,
  buildFilterSearch,
  collectLeafKeys,
  compareItemsByCreatedAt,
  moveDiffMemberOnePlace,
  withDiffCoverFirst,
  dedupeItemsById,
  findTagPath,
  formatBinarySize,
  formatBooleanLabel,
  formatTaskKindLabel,
  formatTaskStatusLabel,
  getBackgroundTaskState,
  similarityBatchSummary,
  getBackgroundTaskSchedule,
  isBackgroundTask,
  getCommonBatchTagIds,
  prepareItemTagUpdate,
  getDiffGroupActionState,
  getDefaultDiffGroupCoverId,
  getFinalTagIdsAfterRemoval,
  getItemDetailMediaUrl,
  getListItemDeleteActionState,
  getMasonryMetrics,
  getPictureRowLayoutsHeight,
  getSourceUrlDomain,
  getTagTreeStats,
  getTaskKey,
  isDiffCoverItem,
  isImageItem,
  canFindSimilar,
  removesSimilarityReference,
  similarityDiffSelection,
  mergeSourceUrls,
  normalizeDateParam,
  normalizeSourceUrls,
  parseFiltersFromSearch,
  parseSourceUrlInput,
  pathToNavKey,
  pathToPictureId,
  pathToTagParentId,
  replacePictureTagFilter,
  retainPictureSelection,
  selectDiffGroupReplacementItem,
  snapshotDiffGroupItems,
  toDayBoundaryUnixSeconds,
  toExternalSourceUrl,
  toNavMenuItems,
  toTagOptions,
  validatePictureFilterDraft
} from '../src/pages/home/utils.js'
import { getPictureTagContextMenuAction } from '../src/pages/home/sections/getPictureTagContextMenuAction.js'
import type { ItemSummary, TagTreeNode } from '../src/pages/home/types.js'
import request, { addRequestFailureListener, downloadFile } from '../src/utils/request.js'

type TestCase = {
  name: string
  run: () => void | Promise<void>
}

const tests: TestCase[] = []

const test = (name: string, run: () => void | Promise<void>) => tests.push({ name, run })

class FakeElement {
  id = ''
  className = ''
  textContent = ''
  type = ''
  href = ''
  download = ''
  children: FakeElement[] = []
  classList = { add: (..._names: string[]) => undefined }
  appendChild = (child: FakeElement) => {
    this.children.push(child)
    return child
  }
  addEventListener = (..._args: unknown[]) => undefined
  setAttribute = (..._args: unknown[]) => undefined
  click = () => undefined
  remove = () => undefined
}

const fakeBody = new FakeElement()
const createdElements: Array<{ tag: string; element: FakeElement }> = []
const fakeDocument = {
  body: fakeBody,
  getElementById: (_id: string) => null,
  createElement: (tag: string) => {
    const element = new FakeElement()
    createdElements.push({ tag, element })
    return element
  }
}
const fakeWindow = {
  location: { href: '' },
  setTimeout: (_callback: TimerHandler, _delay?: number) => 1,
  clearTimeout: (_id?: number) => undefined,
  requestAnimationFrame: (_callback: FrameRequestCallback) => 1,
  cancelAnimationFrame: (_id: number) => undefined,
  getComputedStyle: (_element: Element) => ({ transitionDuration: '0s' }) as CSSStyleDeclaration,
  URL
}
Object.assign(globalThis, {
  document: fakeDocument as unknown as Document,
  window: fakeWindow as unknown as Window & typeof globalThis
})

const setFetch = (implementation: typeof fetch) => {
  Object.defineProperty(globalThis, 'fetch', {
    value: implementation,
    configurable: true,
    writable: true
  })
}

const assert = (condition: unknown, message: string) => {
  if (!condition) throw new Error(message)
}

const equal = (actual: unknown, expected: unknown, message = 'values differ') => {
  if (!Object.is(actual, expected)) {
    throw new Error(`${message}: expected ${String(expected)}, received ${String(actual)}`)
  }
}

const deepEqual = (actual: unknown, expected: unknown, message = 'values differ') => {
  const actualJson = JSON.stringify(actual)
  const expectedJson = JSON.stringify(expected)
  if (actualJson !== expectedJson) {
    throw new Error(`${message}: expected ${expectedJson}, received ${actualJson}`)
  }
}

const item = (overrides: Partial<ItemSummary> = {}): ItemSummary => ({
  id: 1,
  name: 'item',
  created_at: '2026-01-01T00:00:00Z',
  width: 1,
  height: 1,
  file_type: 'PNG',
  file_path: 'item.png',
  ...overrides
})

test('intake titles prefer real titles and fall back to the external artwork id', () => {
  const base = { id: 12, provider: 'pixiv', source_key: '987', metadata: {} }
  equal(intakeTitle(base), 'Pixiv 作品 #987')
  equal(intakeTitle({ ...base, metadata: { title: '987' } }), 'Pixiv 作品 #987')
  equal(intakeTitle({ ...base, metadata: { title: '  作品名  ' } }), '作品名')
  equal(intakeTitle({ ...base, provider: 'other' }), '来源内容 #987')
})

test('intake matching includes the artist name and deduplicates only exact trimmed terms', () => {
  deepEqual(intakeMatchTerms(['原神', '画师 A', '原神'], ' 画师 A '), ['原神', '画师 A'])
  deepEqual(intakeMatchTerms([], ' Artist Name '), ['Artist Name'])
  deepEqual(intakeMatchTerms(['Miku', 'miku', 'Ｍｉｋｕ'], 'Miku'), ['Miku', 'miku', 'Ｍｉｋｕ'])
  deepEqual(intakeMatchTerms(['  ', '原神'], null), ['原神'])
  deepEqual(intakeMatchTerms(undefined, ' '), [])
  const tags = Array.from({ length: 100 }, (_, index) => `tag-${index}`)
  equal(intakeMatchTerms(tags, 'Artist').length, 101)
  equal(tags.length, 100)
})

test('promoting an alias swaps names without losing search terms or mutating the original draft', () => {
  const aliases = ['初音ミク', 'Hatsune Miku', '']
  const swapped = swapTagNameWithAlias('初音未来', aliases, 0)
  deepEqual(swapped, { name: '初音ミク', aliases: ['初音未来', 'Hatsune Miku'] })
  deepEqual(aliases, ['初音ミク', 'Hatsune Miku', ''])
  deepEqual(swapTagNameWithAlias(swapped.name, swapped.aliases, 0), { name: '初音未来', aliases: ['初音ミク', 'Hatsune Miku'] })
  deepEqual(swapTagNameWithAlias('name', ['other'], 9), { name: 'name', aliases: ['other'] })
  deepEqual(swapTagNameWithAlias('', ['新标签'], 0), { name: '新标签', aliases: [] })
  equal(swapTagNameWithAlias('x'.repeat(201), ['alias'], 0).name, 'x'.repeat(201))
})

test('creating a source tag preserves the source word as an alias only when renamed', () => {
  deepEqual(sourceTagCreatePayload(' source ', 'source', null), { name: 'source', parent_id: null, aliases: [] })
  deepEqual(sourceTagCreatePayload('シトラリ', '茜特菈莉', 7), { name: '茜特菈莉', parent_id: 7, aliases: ['シトラリ'] })
  deepEqual(sourceTagCreatePayload('miku', 'Miku', null).aliases, ['miku'])
})

test('pasted aliases split lines while preserving punctuation and internal spaces', () => {
  deepEqual(splitPastedAliases('', 0, 0, ' 初音ミク\r\nHatsune Miku\n名称,含逗号\n'), ['初音ミク', 'Hatsune Miku', '名称,含逗号'])
  deepEqual(splitPastedAliases('prefix old suffix', 7, 10, 'one\ntwo'), ['prefix one', 'two suffix'])
})

test('source tag suggestions never overwrite an edited draft or accept an old review response', () => {
  const session = new TagSuggestionSession()
  session.open('41:staged')
  const initial = session.begin()
  session.edit()
  equal(session.accepts(initial), true)
  equal(session.edited, true) // The hook may show results, but must not prefill.
  const rematch = session.begin()
  equal(session.accepts(initial), false)
  equal(session.accepts(rematch), true)
  equal(session.edited, true) // Rematching must not reset the user's decision.
  session.open('42:staged')
  equal(session.accepts(rematch), false)
  equal(session.edited, false)
  const second = session.begin()
  session.open('')
  session.open('42:staged')
  equal(session.accepts(second), false) // Even reopening the same Item is a new draft.
})

test('pinyin search accepts both keyboard and written forms of ü', () => {
  for (const query of ['lv', 'lü', 'lu:', 'lu\u0308', 'LV SE', 'lüse', '绿色']) {
    assert(matchesSearchKeyword(['绿色'], query), `green search: ${query}`)
  }
  assert(matchesSearchKeyword(['女孩'], 'nvhai'), 'nü accepts v')
  assert(matchesSearchKeyword(['颜色', '绿茶'], 'lvcha'), 'pinyin matches aliases')
  equal(matchesSearchKeyword(['绿色'], 'luse'), false)
})

test('tag aliases search all tags and select every exact matched candidate once', () => {
  const tree = [{ id: 1, name: '角色', children: [{ id: 2, name: '初音未来', aliases: ['初音ミク', 'Hatsune Miku', '歌姬'] }] }]
  const option = toTagOptions(tree)[0].children![0]
  deepEqual(option.searchKeywords, ['初音ミク', 'Hatsune Miku', '歌姬'])
  equal(option.label, '初音未来')
  for (const query of ['初音ミク', 'hatsune', 'geji', 'gj']) assert(matchesSearchKeyword([option.label, ...option.searchKeywords!], query), `alias search: ${query}`)
  deepEqual(matchedTagIds([
    { term: '初音ミク', status: 'matched', candidates: [{ id: 2, name: '初音未来', matched_by: 'alias' }] },
    { term: '初音未来', status: 'matched', candidates: [{ id: 2, name: '初音未来', matched_by: 'name' }] },
    { term: '未知', status: 'unmatched', candidates: [] },
    { term: '共享词', status: 'matched', candidates: [{ id: 3, name: '共享词', matched_by: 'name' }, { id: 4, name: 'b', matched_by: 'alias' }, { id: 2, name: '初音未来', matched_by: 'alias' }] }
  ]), [2, 3, 4])
  deepEqual(mergeSuggestedTags([9, 2], [2, 3]), [9, 2, 3])
  equal(toTagOptions([{ id: 5, name: '旧响应' }])[0].label, '旧响应')
})

test('import result links navigate internally and preserve native browser link actions', () => {
  const navigated: string[] = []
  let prevented = 0
  const event = {
    defaultPrevented: false, button: 0, metaKey: false, ctrlKey: false,
    shiftKey: false, altKey: false, preventDefault: () => { prevented += 1 }
  }
  navigateInternalLink(event, '/pictures/42', (path) => navigated.push(path))
  deepEqual(navigated, ['/pictures/42'])
  equal(prevented, 1)
  for (const change of [
    { metaKey: true }, { ctrlKey: true }, { shiftKey: true }, { altKey: true },
    { button: 1 }, { button: 2 }, { defaultPrevented: true }
  ]) {
    navigateInternalLink({ ...event, ...change }, '/pictures/99', (path) => navigated.push(path))
  }
  deepEqual(navigated, ['/pictures/42'])
  equal(prevented, 1)
})

test('similarity single selection chooses the cover of the whole set, multi-selection limits membership', () => {
  const items = [8, 2, 5].map(id => ({ id, cover: null as number | null }))
  const single = similarityDiffSelection(items, [items[0]])
  equal(single?.primary, 8)
  equal(single?.members.length, 3)
  const subset = similarityDiffSelection(items, [items[0], items[2]])
  equal(subset?.primary, 5)
  equal(subset?.members.map(item => item.id).join(','), '8,5')
  equal(similarityDiffSelection(items, []), null)
  equal(similarityDiffSelection([items[0], { id: 3, cover: 3 }], [items[0]]), null)
})

test('similarity menu matches supported ungrouped file types', () => {
  for (const file_type of [1, 2, 3, 7, 'jpeg', 'PNG', 'webp', 'PSD']) equal(canFindSimilar(item({ file_type })), true)
  for (const file_type of [4, 5, 6, 'gif', 'AVIF', 'HEIC', 'MP4']) equal(canFindSimilar(item({ file_type })), false)
  equal(canFindSimilar(item({ file_type: 1, diff_cover_id: 1 })), false)
})

test('leave a reference page only when the operation removes its reference', () => {
  equal(removesSimilarityReference(1, 'delete', [1], 1), true)
  equal(removesSimilarityReference(1, 'delete', [2], 2), false)
  equal(removesSimilarityReference(1, 'combine', [1, 2], 2), true)
  equal(removesSimilarityReference(1, 'combine', [1, 2], 1), false)
  equal(removesSimilarityReference(1, 'create', [1, 2], 1), true)
  equal(removesSimilarityReference(1, 'ignore_pair', [1, 2], 1), false)
})

test('media type and diff-cover detection', () => {
  assert(isImageItem(item({ file_type: 'png' })), 'lowercase image type should be accepted')
  assert(isImageItem(item({ file_type: 2 })), 'numeric PNG type should be accepted')
  assert(!isImageItem(item({ file_type: 0 })), 'unknown numeric type must not be an image')
  assert(!isImageItem(item({ file_type: 0x1000001 })), 'video type must not be an image')
  assert(!isImageItem(item({ file_type: 8 })), 'unknown numeric image-range type must not be accepted')
  assert(isDiffCoverItem(item({ id: 8, diff_cover_id: 8 })), 'cover should match its own id')
  assert(!isDiffCoverItem(item({ id: 8, diff_cover_id: 9 })), 'member is not a cover')
  equal(getItemDetailMediaUrl(item({ id: 8, file_type: 'PNG' })), '/api/item/detail/8')
  equal(getItemDetailMediaUrl(item({ id: 8, file_type: 'PSD' })), '/api/item/snapshot/8')
})

test('list-item deletion follows returned permission and protects diff groups', () => {
  deepEqual(getListItemDeleteActionState(item()), { visible: false, disabled: false })
  deepEqual(getListItemDeleteActionState(item({ allowed_actions: ['delete'] })), { visible: true, disabled: false })
  deepEqual(getListItemDeleteActionState(item({ id: 8, diff_cover_id: 8, allowed_actions: ['delete'] })), {
    visible: true,
    disabled: true
  })
  deepEqual(getListItemDeleteActionState(item({ id: 8, diff_cover_id: 3, allowed_actions: ['delete'] })), {
    visible: true,
    disabled: true
  })
})

test('source URL normalization and merging', () => {
  deepEqual(
    normalizeSourceUrls([{ url: ' https://a.example/x ' }, 'https://b.example/y', { url: '' }]),
    ['https://a.example/x', 'https://b.example/y']
  )
  deepEqual(parseSourceUrlInput('a.example, b.example\n\n c.example'), [
    'a.example',
    'b.example',
    'c.example'
  ])
  deepEqual(mergeSourceUrls(['a', 'b'], ['b', 'c', '']), ['a', 'b', 'c'])
  equal(getSourceUrlDomain('https://sub.example.com/path'), 'sub.example.com')
  equal(getSourceUrlDomain('not a url'), 'not a url')
  equal(toExternalSourceUrl('example.com/a'), 'https://example.com/a')
  equal(toExternalSourceUrl('//cdn.example.com/a'), '//cdn.example.com/a')
})

test('filter query parsing and serialization round trip', () => {
  const filters = parseFiltersFromSearch(
    '?order=asc&tag_ids=1,%202&start_date=2026-02-03&end_date=2026-02-04'
  )
  deepEqual(filters, {
    order: 'asc',
    tagIds: ['1', '2'],
    startTime: '2026-02-03',
    endTime: '2026-02-04'
  })
  equal(
    buildFilterSearch(filters),
    '?order=asc&tag_ids=1%2C2&start_date=2026-02-03&end_date=2026-02-04'
  )
  assert(areFiltersEqual(filters, parseFiltersFromSearch(buildFilterSearch(filters))), 'round trip')
  assert(!areFiltersEqual(filters, { ...filters, tagIds: ['2', '1'] }), 'tag order matters')
  deepEqual(parseFiltersFromSearch('?order=invalid&start_date=bad'), {
    order: 'desc',
    tagIds: [],
    startTime: '',
    endTime: ''
  })
})

test('tag filter application replaces tags and preserves other picture filters', () => {
  deepEqual(replacePictureTagFilter({
    order: 'asc',
    tagIds: ['403', '404'],
    startTime: '2026-02-03',
    endTime: '2026-02-04'
  }, ['404', '405']), {
    order: 'asc',
    tagIds: ['404', '405'],
    startTime: '2026-02-03',
    endTime: '2026-02-04'
  })
})

test('date normalization and day boundaries reject invalid dates', () => {
  equal(normalizeDateParam('2026-02-03'), '2026-02-03')
  equal(normalizeDateParam('not-a-date'), '')
  equal(normalizeDateParam('2023-02-29'), '')
  equal(normalizeDateParam('2026-13-01'), '')
  equal(toDayBoundaryUnixSeconds('2024-02-29', 'start').length, 10)
  equal(toDayBoundaryUnixSeconds('2023-02-29', 'start'), '')
  equal(toDayBoundaryUnixSeconds('2026-13-01', 'end'), '')
  const start = Number(toDayBoundaryUnixSeconds('2026-02-03', 'start'))
  const end = Number(toDayBoundaryUnixSeconds('2026-02-03', 'end'))
  equal(end - start, 86_399)
})

test('picture selection covers single, toggle, range and stale targets', () => {
  deepEqual(applyPictureSelection([1, 2, 3, 4], [], null, 2), {
    selectedIds: [2],
    anchorId: 2
  })
  deepEqual(applyPictureSelection([1, 2, 3, 4], [2], 2, 2), {
    selectedIds: [],
    anchorId: 2
  })
  deepEqual(applyPictureSelection([1, 2, 3, 4], [1, 3], 3, 1, { ctrlKey: true }), {
    selectedIds: [3],
    anchorId: 1
  })
  deepEqual(applyPictureSelection([1, 2, 3, 4], [3], 3, 1, { shiftKey: true }), {
    selectedIds: [1, 2, 3],
    anchorId: 3
  })
  deepEqual(applyPictureSelection([1, 2, 3, 4], [99], 99, 2, { shiftKey: true }), {
    selectedIds: [2],
    anchorId: 2
  })
  deepEqual(applyPictureSelection([1, 2], [1], 1, 9, { shiftKey: true }), {
    selectedIds: [1],
    anchorId: 1
  })
  deepEqual(retainPictureSelection([1, 2, 3], new Set([1, 3])), [1, 3])
})

test('filter drafts validate a complete filter workspace before applying it', () => {
  deepEqual(validatePictureFilterDraft({
    tagIds: ['1', '2', '1', ' '], startTime: '2026-02-03', endTime: '2026-02-04'
  }), {
    draft: { tagIds: ['1', '2'], startTime: '2026-02-03', endTime: '2026-02-04' },
    error: ''
  })
  equal(validatePictureFilterDraft({
    tagIds: [], startTime: '2023-02-29', endTime: ''
  }).error, '请选择有效的开始日期。')
  equal(validatePictureFilterDraft({
    tagIds: [], startTime: '', endTime: '2023-02-29'
  }).error, '请选择有效的结束日期。')
  equal(validatePictureFilterDraft({
    tagIds: [], startTime: '2026-02-05', endTime: '2026-02-04'
  }).error, '结束日期不能早于开始日期。')
})

test('masonry layout balances estimated column heights', () => {
  const items = [
    item({ id: 1, width: 100, height: 100 }),
    item({ id: 2, width: 100, height: 300 }),
    item({ id: 3, width: 200, height: 100 })
  ]
  deepEqual(buildMasonryColumnItems(items, 2, 100).map((column) => column.map((entry) => entry.id)), [
    [1, 3],
    [2]
  ])
  equal(buildMasonryColumnItems(items, 0, 100).length, 1)
  deepEqual(getMasonryMetrics(730, 360), { columns: 2, columnWidth: 360 })
  deepEqual(getMasonryMetrics(0, 240), { columns: 1, columnWidth: 240 })
})

test('row layout justifies full rows and keeps the final row at target height', () => {
  const rows = buildPictureRowLayouts([
    item({ id: 1, width: 100, height: 100 }),
    item({ id: 2, width: 100, height: 100 }),
    item({ id: 3, width: 0, height: 0 })
  ], 200, 410)
  equal(rows.length, 2)
  equal(rows[0].height, 200)
  deepEqual(rows[0].items.map((entry) => entry.width), [200, 200])
  equal(rows[1].height, 200)
  equal(rows[1].items[0].width, 200)
  equal(getPictureRowLayoutsHeight(rows), 410)
  deepEqual(buildPictureRowLayouts([], 200, 410), [])
  deepEqual(buildPictureRowLayouts([item()], 200, 0), [])
})

test('batch tag normalization intersects every requested item', () => {
  deepEqual(getCommonBatchTagIds([
    { item_id: 1, tags: [{ id: 7, name: 'a' }, { id: 8, name: 'b' }] },
    { item_id: 2, tags: [{ id: 8, name: 'b' }, { id: 9, name: 'c' }] }
  ], [1, 2]), ['8'])
  deepEqual(getCommonBatchTagIds({
    1: [{ id: 7, name: 'a' }],
    2: [{ id: 7, name: 'a' }]
  }, [1, 2]), ['7'])
  equal(getCommonBatchTagIds([{ item_id: 1, tags: [] }], [1, 2]), null)
  equal(getCommonBatchTagIds([{ item_id: 'bad', tags: [] }], [1]), null)
  equal(getCommonBatchTagIds({}, []), null)
  deepEqual(getFinalTagIdsAfterRemoval([
    { id: 7, name: 'a' }, { id: 8, name: 'b' }, { id: 8, name: 'duplicate' }
  ], 7), [8])
  deepEqual(getFinalTagIdsAfterRemoval([{ id: 7, name: 'a' }], 7), [])
})

test('item collection helpers deduplicate, order and choose replacement covers', () => {
  const first = item({ id: 1, name: 'first', created_at: '2026-01-01T00:00:00Z' })
  const second = item({ id: 2, created_at: '2026-01-02T00:00:00Z' })
  const invalid = item({ id: 3, created_at: 'invalid' })
  deepEqual(dedupeItemsById([first, { ...first, name: 'duplicate' }, second]).map((entry) => entry.name), [
    'first', 'item'
  ])
  assert(compareItemsByCreatedAt(first, second, 'asc') < 0, 'ascending dates')
  assert(compareItemsByCreatedAt(first, second, 'desc') > 0, 'descending dates')
  assert(compareItemsByCreatedAt(invalid, second, 'asc') > 0, 'invalid dates sort last')
  equal(selectDiffGroupReplacementItem([first, second], 1), null)
  equal(selectDiffGroupReplacementItem([first, second, invalid], 1)?.id, 2)
  equal(selectDiffGroupReplacementItem([first, invalid, second], 1)?.id, 3)
  assert(compareItemsByCreatedAt(first, { ...first, id: first.id + 1 }, 'desc') < 0, 'same timestamp preserves insertion order')
  equal(getDefaultDiffGroupCoverId([second, invalid, first]), 1)
  equal(getDefaultDiffGroupCoverId([]), null)
})

test('group reordering preserves the cover, boundaries and original snapshot', () => {
  const ids = [5, 8, 2, 1]
  deepEqual(moveDiffMemberOnePlace(ids, 2, -1), [5, 2, 8, 1])
  deepEqual(moveDiffMemberOnePlace(ids, 8, 1), [5, 2, 8, 1])
  for (const [id, step] of [[5, 1], [8, -1], [1, 1], [9, 1]] as const) {
    equal(moveDiffMemberOnePlace(ids, id, step), null)
  }
  deepEqual(ids, [5, 8, 2, 1])
  deepEqual(withDiffCoverFirst(ids.map((id) => item({ id })), 2).map((member) => member.id), [2, 5, 8, 1])
})

test('diff group actions create, assign or merge existing covers with ordinary pictures', () => {
  const cover = item({ id: 1, diff_cover_id: 1 })
  const plain = item({ id: 2, diff_cover_id: null })
  const otherCover = item({ id: 3, diff_cover_id: 3 })
  deepEqual(getDiffGroupActionState(cover, [cover, plain], false), {
    kind: 'assign', coverId: 1, disabled: false, targetIds: [1, 2]
  })
  deepEqual(getDiffGroupActionState(cover, [cover, otherCover, plain], false), {
    kind: 'merge', coverId: null, disabled: false, targetIds: [1, 3, 2]
  })
  equal(getDiffGroupActionState(cover, [cover, otherCover, item({ id: 5, diff_cover_id: 3 })], false).disabled, true)
  deepEqual(getDiffGroupActionState(plain, [plain, item({ id: 4 })], true), {
    kind: 'create', coverId: null, disabled: false, targetIds: [2, 4]
  })
  equal(getDiffGroupActionState(item({ id: 9 }), [cover, plain], true).targetIds[0], 9)
  equal(getDiffGroupActionState(item({ id: 9 }), [plain, item({ id: 4 })], true).disabled, true)
})

test('diff group dialog retains all four targets when selection and list change', () => {
  const selected = [36248, 36247, 36246, 36245].map((id) => item({ id }))
  // Menu and dialog each freeze targets at their own boundary.
  const menuTargets = snapshotDiffGroupItems(selected)
  selected.pop()
  const dialogTargets = snapshotDiffGroupItems(menuTargets)
  menuTargets.splice(0, 1)
  menuTargets[0].id = 99999
  const coverId = getDefaultDiffGroupCoverId(dialogTargets)
  const payload = JSON.parse(JSON.stringify({
    cover_item_id: coverId,
    item_ids: dialogTargets.map((entry) => entry.id)
  }))
  deepEqual(payload, { cover_item_id: 36245, item_ids: [36248, 36247, 36246, 36245] })
})

test('tag tree conversion, path lookup and statistics', () => {
  const tree: TagTreeNode[] = [
    {
      id: 1,
      name: 'root',
      children: [{ id: 2, name: 'child', children: [{ id: 3, name: 'leaf' }] }]
    },
    { id: 4, name: 'second' }
  ]
  deepEqual(toTagOptions(tree), [
    {
      key: '1',
      label: 'root',
      children: [{ key: '2', label: 'child', children: [{ key: '3', label: 'leaf', children: [] }] }]
    },
    { key: '4', label: 'second', children: [] }
  ])
  deepEqual(findTagPath(tree, 3).map((node) => node.id), [1, 2, 3])
  deepEqual(findTagPath(tree, 99), [])
  deepEqual(getTagTreeStats(tree), { totalCount: 4, rootCount: 2, maxDepth: 3 })
  deepEqual(getTagTreeStats([]), { totalCount: 0, rootCount: 0, maxDepth: 0 })
})

test('pagination keeps boundary pages and neighbors in order without duplicates', () => {
  deepEqual(getPageEntries(1, 1), [1])
  deepEqual(getPageEntries(2, 5), [1, 2, 3, 4, 5])
  deepEqual(getPageEntries(2, 12), [1, 2, 3, 4, { start: 5, end: 11 }, 12])
  deepEqual(getPageEntries(6, 12), [1, { start: 2, end: 3 }, 4, 5, 6, 7, 8, { start: 9, end: 11 }, 12])
  deepEqual(getPageEntries(11, 12), [1, { start: 2, end: 8 }, 9, 10, 11, 12])
})

test('pagination expands both ends of a gap and merges overlapping pages', () => {
  deepEqual(getPagesFromGap({ start: 5, end: 5 }), [5])
  deepEqual(getPagesFromGap({ start: 2, end: 6 }), [2, 3, 4, 5, 6])
  deepEqual(getPagesFromGap({ start: 2, end: 7 }), [2, 3, 4, 5, 6, 7])
  const expanded = getPagesFromGap({ start: 2, end: 11 })
  deepEqual(expanded, [2, 3, 4, 9, 10, 11])
  deepEqual(getPageEntries(14, 17, expanded), [
    1, 2, 3, 4, { start: 5, end: 8 }, 9, 10, 11, 12, 13, 14, 15, 16, 17
  ])
})

test('navigation helpers preserve leaves and parse picture ids', () => {
  const menu = toNavMenuItems([
    {
      code: 'pictures',
      name: 'Pictures',
      subMenu: [{ code: 'recent', name: 'Recent', subMenu: [] }]
    },
    { code: 'tags', name: 'Tags', subMenu: [] }
  ])
  deepEqual(collectLeafKeys(menu), ['recent', 'tags'])
  equal(pathToNavKey('/pictures/42', 'fallback'), 'pictures')
  equal(pathToNavKey('/', 'fallback'), 'fallback')
  equal(pathToPictureId('/pictures/42'), 42)
  equal(pathToPictureId('/pictures/not-a-number'), null)
  equal(pathToPictureId('/tags/42'), null)
  equal(pathToNavKey('/tags/42', 'fallback'), 'tags')
  equal(pathToTagParentId('/tags/42'), 42)
  equal(pathToTagParentId('/tags'), null)
  equal(pathToTagParentId('/tags/0'), null)
  equal(pathToTagParentId('/tags/42/11'), null)
  equal(pathToTagParentId('/tags/9007199254740992'), null)
})

test('similarity batch distinguishes missing data and both queue priorities', () => {
  equal(similarityBatchSummary(null), null)
  equal(similarityBatchSummary({ last_batch: '8' }), null)
  equal(similarityBatchSummary({ last_batch: 0 }), null)
  equal(similarityBatchSummary({ last_batch: 8 })?.priority, '未记录')
  const batch = similarityBatchSummary({ last_batch: 3, retry_first: false })
  equal(batch?.count, 3)
  equal(batch?.priority, '新图片')
  equal(similarityBatchSummary({ last_batch: 1, retry_first: true })?.priority, '待重试图片')
})

test('background task categories and scheduling do not imply finite progress', () => {
  for (const kind of ['generate_missing_snapshots', 'crawler']) {
    assert(isBackgroundTask({ kind }), `${kind} must remain a background task for older servers`)
  }
  assert(isBackgroundTask({ kind: 'future_background', category: 'background' }), 'category comes from server')
  assert(!isBackgroundTask({ kind: 'refresh_thumbnails', category: 'one_off' }), 'manual refresh is finite')
  assert(!isBackgroundTask({ kind: 'eagle_import' }), 'manual import is finite')
  equal(getBackgroundTaskState({ status: 'queued', scheduled_at: 200 }, 100).label, '等待下次执行')
  equal(getBackgroundTaskState({ status: 'queued', scheduled_at: 100 }, 100).label, '等待 Worker')
  equal(getBackgroundTaskState({ status: 'queued' }, 100).label, '等待 Worker')
  equal(getBackgroundTaskState({ status: 'retrying', scheduled_at: 200 }, 100).label, '等待重试')
  equal(getBackgroundTaskState({ status: 'retrying', scheduled_at: 0 }, 100).label, '等待 Worker 重试')
  equal(getBackgroundTaskState({ status: 'running' }).label, '本轮执行中')
  equal(getBackgroundTaskState({ status: 'failed' }).tone, 'is-error')
  equal(getBackgroundTaskState({ status: 'cancelled' }).label, '调度已停止')
  equal(getBackgroundTaskSchedule({ status: 'running', scheduled_at: 0 }), '本轮结束后安排')
  equal(getBackgroundTaskSchedule({ status: 'failed', scheduled_at: 200 }, 100), '未安排')
  equal(getBackgroundTaskSchedule({ status: 'queued' }, 100), '等待 Worker 领取')
  assert(getBackgroundTaskSchedule({ status: 'queued', scheduled_at: 100 }, 100).startsWith('已到期 · '), 'due time is explicit')
  assert(!getBackgroundTaskSchedule({ status: 'queued', scheduled_at: 200 }, 100).includes('已到期'), 'future schedule is not due')
})

test('task and size labels cover known, unknown and empty values', () => {
  equal(formatTaskKindLabel('generate_snapshot'), '生成预览图')
  equal(formatTaskKindLabel('refresh_thumbnails'), '重刷缩略图')
  equal(formatTaskKindLabel('dispatch_events'), '事件调度')
  equal(formatTaskKindLabel('similarity'), '图片相似度分析')
  assert(isBackgroundTask({ kind: 'similarity' }), 'similarity is periodic')
  equal(formatTaskKindLabel('custom'), 'custom')
  equal(formatTaskStatusLabel('cancel_requested'), '取消中')
  equal(formatTaskStatusLabel('custom'), 'custom')
  equal(formatBooleanLabel(true), '是')
  equal(formatBooleanLabel(false), '否')
  equal(formatBooleanLabel(undefined), '-')
  equal(formatBinarySize(0), '0 B')
  equal(formatBinarySize(1024), '1.00 KiB')
  equal(formatBinarySize(1024 ** 2), '1.00 MiB')
  equal(formatBinarySize(Number.NaN), '-')
  equal(getTaskKey({ id: 'job-id' }, 2), 'job-id')
  equal(getTaskKey({}, 2), 'task-2')
})

test('picture tag context action follows permission and current selection', () => {
  const calls: number[][] = []
  const denied = getPictureTagContextMenuAction({
    item: item({ id: 7 }),
    selectedListItemIds: [7, 8],
    selectedListItemIdSet: new Set([7, 8]),
    canBatchAddItemTag: false,
    openAddItemTagDialog: (ids) => calls.push(ids ?? [])
  })
  equal(denied, null)

  const selected = getPictureTagContextMenuAction({
    item: item({ id: 7 }),
    selectedListItemIds: [7, 8],
    selectedListItemIdSet: new Set([7, 8]),
    canBatchAddItemTag: true,
    openAddItemTagDialog: (ids) => calls.push(ids ?? [])
  })
  equal(selected?.label, '批量编辑标签')
  selected?.onClick?.()

  const unselected = getPictureTagContextMenuAction({
    item: item({ id: 9 }),
    selectedListItemIds: [7, 8],
    selectedListItemIdSet: new Set([7, 8]),
    canBatchAddItemTag: true,
    openAddItemTagDialog: (ids) => calls.push(ids ?? [])
  })
  equal(unselected?.label, '编辑标签')
  unselected?.onClick?.()
  deepEqual(calls, [[7, 8], [9]])
})

test('tag edits have no submit payload while the initial selection is pending', () => {
  equal(prepareItemTagUpdate([1, 2], null, []), null)
})

test('failed and incomplete tag reads cannot become a clear-all edit', () => {
  for (const response of [null, [{ item_id: 1, tags: [] }], { 1: [], 2: [{}] }]) {
    const initial = getCommonBatchTagIds(response, [1, 2])
    equal(prepareItemTagUpdate([1, 2], initial, ['7']), null)
  }
  deepEqual(prepareItemTagUpdate([1], ['7'], []), {
    added: 0, removed: 1, body: { item_ids: [1], final_tag_ids: [] }
  })
})

test('only the latest open intake can supply the review target and media draft', async () => {
  const sequence = { current: 0 }
  let finishFirst!: (value: { id: number; selected: number[] }) => void
  const first = loadLatestIntake(sequence, () => new Promise((resolve) => { finishFirst = resolve }))
  const second = await loadLatestIntake(sequence, async () => ({ id: 2, selected: [0, 1] }))
  finishFirst({ id: 1, selected: [0] })
  equal(await first, null)
  deepEqual(second, { id: 2, selected: [0, 1] })
  const closed = loadLatestIntake(sequence, async () => second)
  sequence.current += 1
  equal(await closed, null)
})

test('request parses JSON, text and empty success responses', async () => {
  const calls: Array<{ url: string; init?: RequestInit }> = []
  setFetch((async (url: string | URL | Request, init?: RequestInit) => {
    calls.push({ url: String(url), init })
    if (String(url).endsWith('/json')) {
      return new Response(JSON.stringify({ id: 7 }), {
        headers: { 'content-type': 'application/json' }
      })
    }
    return new Response(' plain text ')
  }) as typeof fetch)

  deepEqual(await request<{ id: number }>('/json'), { id: 7 })
  equal(await request('/text', { expect: 'text', method: 'POST' }), ' plain text ')
  equal(await request('/none', { expect: 'none' }), true)
  equal(calls[1].init?.method, 'POST')
  equal(calls[1].init?.credentials, 'include')
  assert(calls[0].init?.signal instanceof AbortSignal, 'request should attach an abort signal')
})

test('request can force JSON parsing when the response content type is missing', async () => {
  setFetch((async () => new Response(JSON.stringify({ items: [{ id: 'job-1' }] }))) as typeof fetch)
  deepEqual(await request<{ items: Array<{ id: string }> }>('/jobs', { expect: 'json' }), {
    items: [{ id: 'job-1' }]
  })
})

test('request reports HTTP failures and delegates unauthorized navigation', async () => {
  setFetch((async () => new Response('session expired', { status: 401 })) as typeof fetch)
  const failures: Array<{ message: string; status?: number; reason: string }> = []
  const callbackCalls: string[] = []
  const removeListener = addRequestFailureListener((failure) => failures.push(failure))
  const result = await request('/private', {
    onUnauthorized: () => callbackCalls.push('unauthorized'),
    onError: (message) => callbackCalls.push(`error:${message}`),
    onFailure: (message) => callbackCalls.push(`failure:${message}`)
  })
  removeListener()

  equal(result, null)
  deepEqual(callbackCalls, [
    'error:session expired',
    'failure:session expired',
    'unauthorized'
  ])
  deepEqual(failures, [{
    url: '/private', method: 'GET', message: 'session expired', status: 401, reason: 'http'
  }])
})

test('request rejects invalid and validation-failing JSON', async () => {
  let responseIndex = 0
  setFetch((async () => {
    responseIndex += 1
    if (responseIndex === 1) {
      return new Response('{', { headers: { 'content-type': 'application/json' } })
    }
    return new Response(JSON.stringify({ id: 'wrong' }), {
      headers: { 'content-type': 'application/json' }
    })
  }) as typeof fetch)
  const messages: string[] = []
  equal(await request('/invalid', { onError: (message) => messages.push(message) }), null)
  equal(await request('/validation', {
    validate: (data) => typeof (data as { id?: unknown }).id === 'number' || 'Invalid item response.',
    onError: (message) => messages.push(message)
  }), null)
  deepEqual(messages, ['Invalid server response.', 'Invalid item response.'])
})

test('request distinguishes network errors from abort timeouts', async () => {
  const messages: string[] = []
  setFetch((async () => { throw new Error('offline') }) as typeof fetch)
  equal(await request('/offline', { onError: (message) => messages.push(message) }), null)
  setFetch((async () => { throw new DOMException('aborted', 'AbortError') }) as typeof fetch)
  equal(await request('/slow', { onError: (message) => messages.push(message) }), null)
  deepEqual(messages, ['Network error.', 'Request timeout.'])
})

test('request allows synchronous imports to wait without changing the default timeout', async () => {
  const previousSetTimeout = fakeWindow.setTimeout
  const previousClearTimeout = fakeWindow.clearTimeout
  const delays: Array<number | undefined> = []
  const cleared: Array<number | undefined> = []
  fakeWindow.setTimeout = (_callback, delay) => { delays.push(delay); return delays.length }
  fakeWindow.clearTimeout = (id) => { cleared.push(id) }
  setFetch((async () => new Response('{"status":"imported"}', {
    headers: { 'content-type': 'application/json' }
  })) as typeof fetch)
  try {
    await request('/normal')
    await request('/custom', { timeoutMs: 60_000 })
    deepEqual(await request('/intakes/1/approve', { method: 'POST', timeoutMs: 0 }), { status: 'imported' })
    deepEqual(delays, [5000, 60_000])
    deepEqual(cleared, [1, 2])
  } finally {
    fakeWindow.setTimeout = previousSetTimeout
    fakeWindow.clearTimeout = previousClearTimeout
  }
})

test('download uses UTF-8 response filenames and supports explicit overrides', async () => {
  setFetch((async () => new Response(new Blob(['image']), {
    headers: { 'content-disposition': "attachment; filename*=UTF-8''hello%20world.png" }
  })) as typeof fetch)
  assert(await downloadFile('/download'), 'download should succeed')
  const responseAnchors = createdElements.filter((entry) => entry.tag === 'a')
  const responseAnchor = responseAnchors[responseAnchors.length - 1]?.element
  equal(responseAnchor?.download, 'hello world.png')

  assert(await downloadFile('/download', { filename: 'explicit.png' }), 'named download should succeed')
  const explicitAnchors = createdElements.filter((entry) => entry.tag === 'a')
  const explicitAnchor = explicitAnchors[explicitAnchors.length - 1]?.element
  equal(explicitAnchor?.download, 'explicit.png')
})

test('download reports HTTP and network failures without creating a file', async () => {
  setFetch((async () => new Response('', { status: 403 })) as typeof fetch)
  equal(await downloadFile('/denied'), false)
  setFetch((async () => { throw new Error('offline') }) as typeof fetch)
  equal(await downloadFile('/offline'), false)
})

test('intake artist labels stay separate and resolve exact aliases without changing tag IDs', () => {
  const options = [{ key: '1', label: '人物', children: [{ key: '2', label: '正式画师名', searchKeywords: ['Artist'] }] }, { key: '3', label: '风景' }]
  const marked = markArtistTagOptions(options, ' Artist ', [])
  equal(marked[0].children?.[0].badge, '画师')
  equal(marked[0].children?.[0].key, '2')
  equal(marked[1].badge, undefined)
  equal('badge' in options[0].children![0], false)
  equal(markArtistTagOptions(options, 'artist', [])[0].children?.[0].badge, undefined)
  equal(markArtistTagOptions(options, '', [])[0].children?.[0].badge, undefined)
  const shared = [{ key: '1', label: 'Artist' }, { key: '2', label: 'other', searchKeywords: ['Artist'] }]
  deepEqual(markArtistTagOptions(shared, 'Artist', []).map((option) => option.badge), ['画师', '画师'])
})

test('created tags resolve by formal name when the same word matches other aliases', () => {
  const matches = [{ term: 'new', status: 'matched' as const, candidates: [
    { id: 1, name: 'existing', matched_by: 'alias' as const },
    { id: 2, name: 'new', matched_by: 'name' as const }
  ] }]
  equal(createdTagId(matches, ' new '), 2)
  equal(createdTagId(matches, 'missing'), null)
  equal(createdTagId(null, 'new'), null)
})

test('paused background tasks show pause boundaries and suppress future scheduling labels', () => {
  const task = { kind: 'crawler', status: 'queued', paused: true, scheduled_at: 0 }
  equal(getBackgroundTaskState(task).label, '已暂停')
  equal(getBackgroundTaskSchedule(task), '恢复后继续')
  equal(getBackgroundTaskState({ ...task, status: 'running' }).label, '本轮结束后暂停')
  equal(getBackgroundTaskSchedule({ ...task, status: 'running' }), '本轮结束后暂停')
  equal(getBackgroundTaskState({ ...task, status: 'failed', error: 'failure' }).label, '已暂停')
  equal(getBackgroundTaskState({ ...task, paused: false }, 100).label, '等待 Worker')
})

test('history selection preserves other pages and expresses global filters with exclusions', () => {
  let selection = toggleHistoryRows(emptyHistorySelection(), [1, 2], true)
  selection = toggleHistoryRows(selection, [21, 22], true)
  selection = toggleHistoryRows(selection, [1, 2], false)
  deepEqual(selection.ids, [21, 22])
  const filter = { q: 'name', status: 'failed', artistId: '42' }
  deepEqual(historySelectionPayload(selection, filter), { mode: 'ids', ids: [21, 22] })
  selection = { all: true, ids: [], excluded: [] }
  selection = toggleHistoryRows(selection, [21], false)
  equal(historyRowSelected(selection, 1), true)
  equal(historyRowSelected(selection, 21), false)
  deepEqual(historySelectionPayload(selection, filter), { mode: 'filter', filter: { q: 'name', status: 'failed', artist_id: '42' }, excluded_ids: [21] })
  selection = toggleHistoryRows(selection, [21, 22], true)
  deepEqual(selection.excluded, [])
})

test('background groups retain every shard and summarize mixed states with earliest eligible schedule', () => {
  const tasks = [
    { id: 'a', kind: 'generate_missing_snapshots', status: 'queued', scheduled_at: 30 },
    { id: 'b', kind: 'crawler', status: 'queued', scheduled_at: 10 },
    { id: 'c', kind: 'generate_missing_snapshots', status: 'failed', error: 'failure' },
    { id: 'd', kind: 'generate_missing_snapshots', status: 'queued', scheduled_at: 5, paused: true },
    { id: 'e', kind: 'generate_missing_snapshots', status: 'queued', scheduled_at: 20 }
  ]
  const groups = groupBackgroundTasks(tasks)
  deepEqual(groups.map((group) => group.tasks.map((task) => task.id)), [['a', 'c', 'd', 'e'], ['b']])
  const summary = summarizeBackgroundTasks(groups[0].tasks, 0)
  equal(summary.hasError, true)
  equal(summary.next?.id, 'e')
  equal(summary.states.includes('执行异常 1'), true)
  equal(summary.states.includes('已暂停 1'), true)
  equal(groupBackgroundTasks([{ id: 'x' }, { id: 'y' }]).length, 2)
})

test('collection history filters keep provider for all-page actions', () => {
  const payload = historySelectionPayload({ all: true, ids: [], excluded: [42] }, { q: 'title', status: 'failed', artistId: '', artist: '画师', provider: 'other' })
  deepEqual(payload, { mode: 'filter', filter: { q: 'title', status: 'failed', artist_id: '', artist: '画师', provider: 'other' }, excluded_ids: [42] })
})

test('credential edits retain hidden fields and only submit changed values or explicit removals', () => {
  const session = credentialFieldRow('PHPSESSID', true)
  const device = { ...credentialFieldRow('device_token', true), value: 'updated-test-value' }
  const extra = { ...credentialFieldRow('new_field'), value: 'a=b==' }
  deepEqual(credentialFieldChanges([session, device, extra], ['PHPSESSID', 'device_token', 'removed']), {
    secret: { device_token: 'updated-test-value', new_field: 'a=b==' }, remove_fields: ['removed']
  })
  equal(session.value, '')
})
test('credential rows reject duplicate keys and missing names without exposing field values', () => {
  const privateValue = 'test-private-content'
  for (const rows of [
    [{ ...credentialFieldRow('same'), value: privateValue }, credentialFieldRow('same')],
    [{ ...credentialFieldRow(''), value: privateValue }]
  ]) {
    let message = ''
    try { credentialFieldChanges(rows) } catch (error) { message = (error as Error).message }
    assert(Boolean(message), 'invalid rows should fail')
    assert(!message.includes(privateValue), 'errors must not include values')
  }
})
test('credential field maps safely handle object prototype keys and new empty values', () => {
  const changes = credentialFieldChanges([
    { ...credentialFieldRow('__proto__'), value: 'test-only' }, credentialFieldRow('empty')
  ])
  equal(Object.getPrototypeOf(changes.secret), null)
  equal(changes.secret['__proto__'], 'test-only')
  equal(changes.secret.empty, '')
})

test('push subscriptions submit exactly one room and preserve independent versions', () => {
  const draft = blankDraft()
  draft.room_id = '17'
  draft.version = 4
  draft.condition.steps = [{tag_ids: [9], include_descendants: false}]
  const payload = subscriptionBody(draft)
  equal(payload.room_id,17)
  equal(payload.expected_version,4)
  deepEqual(payload.condition.steps,[{tag_ids:[9], include_descendants:false}])
  equal('room_ids' in payload,false)
  equal('channel_id' in payload,false)
})

test('bot admin IDs remain strings and separate drafts do not share conditions', () => {
  deepEqual(splitAdminIds('4503599627370495, 42\n42，99'), ['4503599627370495','42','99'])
  equal(singleSelection('channel'), 'channel')
  equal(singleSelection(['group', 'channel']), 'channel')
  equal(singleSelection([]), '')
  const first=blankDraft()
  const second=blankDraft()
  first.condition.steps.push({tag_ids:[7], include_descendants:false})
  deepEqual(second.condition.steps,[])
  equal(first.token,'')
})

let failures = 0
for (const current of tests) {
  try {
    await current.run()
    console.log(`ok - ${current.name}`)
  } catch (error) {
    failures += 1
    console.error(`not ok - ${current.name}`)
    console.error(error)
  }
}

if (failures > 0) {
  throw new Error(`${failures} frontend unit test(s) failed`)
}

console.log(`${tests.length} frontend unit tests passed`)
