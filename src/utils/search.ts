/** 兼容全角英文、数字和中文输入法空格。查询只在本地使用。 */
export function normalizeSearch(text: string): string {
  return text.normalize('NFKC').toLowerCase()
}

export function searchTerms(query: string): string[] {
  return [...new Set(normalizeSearch(query).split(/\s+/).filter(Boolean))]
}

/** 每个词都要命中，允许分散在不同字段里。调用处显式选择可搜索的字段。 */
export function matchesFields(terms: string[], ...fields: (string | null | undefined)[]): boolean {
  const text = normalizeSearch(fields.join('\n'))
  return terms.every(term => text.includes(term))
}
