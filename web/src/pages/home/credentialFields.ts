export type CredentialFieldRow = { id: number; name: string; value: string; originalName?: string }
let nextId = 0
export const credentialFieldRow = (name = '', existing = false): CredentialFieldRow => ({
  id: ++nextId, name, value: '', ...(existing ? { originalName: name } : {})
})

export function credentialFieldChanges(rows: CredentialFieldRow[], originalNames: string[] = []) {
  const secret: Record<string, string> = Object.create(null)
  const names = new Set<string>()
  for (const row of rows) {
    const name = row.name.trim()
    if (!name && !row.value) continue
    if (!name) throw new Error('请为每个凭据值填写字段名。')
    if (names.has(name)) throw new Error(`字段名「${name}」重复。`)
    names.add(name)
    // Existing values are never read back. Blank means retain, not erase.
    if (!row.originalName || row.value !== '') secret[name] = row.value
  }
  const remove_fields = originalNames.filter((name) => !names.has(name))
  return { secret, remove_fields }
}
