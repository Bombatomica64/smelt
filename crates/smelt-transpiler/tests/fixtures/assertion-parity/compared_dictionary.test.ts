import { describe, test, expect } from 'vitest'

// A dictionary of lists that is made for one comparison and gone holds copies
// of its arrays. A write between the two is still compared, and a dictionary
// that is kept is the same object afterwards.
type Marks = Record<string, number[]>
type Row = { tags: string[]; n: number }
type Item = { type: symbol; n: number }

function make(): any {
  return { marks: { a: [1], b: [2, 3] }, rows: { x: [{ tags: ['t'], n: 1 }] } }
}
function groups(xs: readonly any[], key: (x: any) => PropertyKey): Record<PropertyKey, any[]> {
  const out: Record<PropertyKey, any[]> = {}
  for (const x of xs) {
    const k = key(x)
    if (!Object.hasOwn(out, k)) { out[k] = [] }
    out[k].push(x)
  }
  return out
}
function add(o: any, by: number): number { o.marks.a.push(by); return by }

const A = Symbol('a')
const B = Symbol('b')
const items: Item[] = [{ type: A, n: 1 }, { type: B, n: 2 }, { type: A, n: 3 }]

describe('compared dictionaries', () => {
  test('T_read_and_compared', () => {
    const o = make()
    const m: Marks = o.marks
    expect(m).toEqual({ a: [1], b: [2, 3] })
  })
  test('F_read_and_compared', () => {
    const o = make()
    const m: Marks = o.marks
    expect(m).toEqual({ a: [1], b: [2, 4] })
  })
  test('T_records_inside', () => {
    const o = make()
    const r: Record<string, Row[]> = o.rows
    expect(r).toEqual({ x: [{ tags: ['t'], n: 1 }] })
  })
  test('T_written_by_a_statement', () => {
    const o = make()
    const m: Marks = o.marks
    o.marks.b.push(4)
    expect(m).toEqual({ a: [1], b: [2, 3, 4] })
  })
  test('F_written_by_a_statement', () => {
    const o = make()
    const m: Marks = o.marks
    o.marks.b.push(4)
    expect(m).toEqual({ a: [1], b: [2, 3] })
  })
  test('T_written_by_the_expected_side', () => {
    const o = make()
    const m: Marks = o.marks
    expect(m).toEqual({ a: [1, add(o, 7)], b: [2, 3] })
  })
  test('T_pushed_by_the_expected_side', () => {
    const o = make()
    const m: Marks = o.marks
    expect(m).toEqual({ a: [1, 2].slice(0, o.marks.a.push(2)), b: [2, 3] })
  })
  test('F_pushed_by_the_expected_side', () => {
    const o = make()
    const m: Marks = o.marks
    expect(m).toEqual({ a: [1, 2].slice(0, o.marks.a.push(2) - 1), b: [2, 3] })
  })
  test('T_records_written_by_a_statement', () => {
    const o = make()
    const r: Record<string, Row[]> = o.rows
    o.rows.x.push({ tags: [], n: 2 })
    expect(r).toEqual({ x: [{ tags: ['t'], n: 1 }, { tags: [], n: 2 }] })
  })
  test('T_emptied', () => {
    const o = make()
    const m: Marks = o.marks
    o.marks.a.length = 0
    expect(m).toEqual({ a: [], b: [2, 3] })
  })
  test('T_every_turn_of_a_loop', () => {
    const o = make()
    for (let i = 0; i < 3; i++) {
      const m: Marks = o.marks
      expect(m.b.length).toBe(2 + i)
      o.marks.b.push(i)
    }
    const m: Marks = o.marks
    expect(m).toEqual({ a: [1], b: [2, 3, 0, 1, 2] })
  })
  test('T_kept_after_a_comparison', () => {
    const o = make()
    const m: Marks = o.marks
    expect(o.marks as Marks).toEqual({ a: [1], b: [2, 3] })
    m.a.push(5)
    o.marks.a.push(6)
    expect(m.a).toEqual([1, 5, 6])
    expect(o.marks as Marks).toEqual({ a: [1, 5, 6], b: [2, 3] })
  })
  test('T_records_kept_after_a_comparison', () => {
    const o = make()
    const row = (o.rows as Record<string, Row[]>).x[0]
    expect(o.rows as Record<string, Row[]>).toEqual({ x: [{ tags: ['t'], n: 1 }] })
    row.tags.push('u')
    o.rows.x[0].tags.push('v')
    expect(o.rows as Record<string, Row[]>).toEqual({ x: [{ tags: ['t', 'u', 'v'], n: 1 }] })
  })
  test('T_symbol_keys', () => {
    const g = groups(items, (item) => item.type) as Record<symbol, Item[]>
    expect(g).toEqual({ [A]: [{ type: A, n: 1 }, { type: A, n: 3 }], [B]: [{ type: B, n: 2 }] })
  })
  test('F_symbol_keys', () => {
    const g = groups(items, (item) => item.type) as Record<symbol, Item[]>
    expect(g).toEqual({ [A]: [{ type: A, n: 1 }, { type: B, n: 3 }], [B]: [{ type: B, n: 2 }] })
  })
})
