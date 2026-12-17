import { match } from "pinyin-pro"

const HAN_CHARACTER = /\p{Script=Han}/u

/** Normalize a likely pinyin query once before scanning conversation titles. */
export function normalizePinyinQuery(query: string): string | null {
  const normalized = query
    .normalize("NFKC")
    .toLowerCase()
    .replace(/[\s'’-]+/g, "")
  return normalized.length >= 2 && /[a-z]/.test(normalized) ? normalized : null
}

/** Lower scores indicate a more compact match earlier in the title. */
export function pinyinMatchCost(query: string, title: string): number | null {
  if (!HAN_CHARACTER.test(title)) return null
  const normalized = title.normalize("NFKC").toLowerCase()
  const indices = match(normalized, query, {
    precision: "first",
    lastPrecision: "start",
    v: true,
  })
  if (!indices?.length) return null
  const first = indices[0]
  const gaps = indices[indices.length - 1] - first + 1 - indices.length
  return first * 100_000 + gaps * 100 + Math.min(normalized.length, 99)
}
