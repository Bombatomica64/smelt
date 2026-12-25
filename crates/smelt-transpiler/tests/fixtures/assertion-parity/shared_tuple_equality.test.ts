import { describe, test, expect } from 'vitest'

// A tuple that is written through a second reference is one shared array in the
// generated Rust, whose own equality is identity. `toEqual` still compares its
// elements, also with a tuple nobody shares; `toBe` still compares the arrays.
type Entry = [string, number]
function raised(entry: Entry): Entry { const same = entry; same[1] += 1; return entry }
function plain(): [string, boolean] { return ['a', true] }
const kept: Entry = ['k', 1]

describe('shared tuple equality', () => {
  test('T_pair', () => { expect(raised(['a', 1])).toEqual(['a', 2]) })
  test('F_pair', () => { expect(raised(['a', 1])).toEqual(['a', 1]) })
  test('T_pair_strict', () => { expect(raised(['a', 1])).toStrictEqual(['a', 2]) })
  test('F_pair_length', () => { expect(raised(['a', 1]) as unknown[]).toEqual(['a']) })
  test('T_nested', () => { expect({ list: [raised(['a', 1])] }).toEqual({ list: [['a', 2]] }) })
  test('F_nested', () => { expect({ list: [raised(['a', 1])] }).toEqual({ list: [['b', 2]] }) })
  test('T_both_shared', () => { expect(raised(['a', 1])).toEqual(raised(['a', 1])) })
  test('T_entries', () => { expect(Object.entries({ a: 2 })[0]).toEqual(raised(['a', 1])) })
  test('T_plain', () => { expect(plain()).toEqual(['a', true]) })
  test('T_same', () => { expect(raised(kept)).toBe(kept) })
  test('F_same', () => { expect(raised(['k', 1])).toBe(kept) })
  test('T_contains', () => { expect([raised(kept)]).toContain(kept) })
  test('F_contains', () => { expect([raised(['k', 1])]).toContain(kept) })
})
