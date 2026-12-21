import { describe, test, expect } from 'vitest'

// A record that is written through a second reference is one shared object in
// the generated Rust, and its handle's own equality is identity. Deep equality
// of a list, dictionary, tuple or optional of such records still compares
// their properties; `toBe` still compares the objects.
interface Person { name: string; age: number }
function birthday(person: Person): Person { person.age += 1; return person }
function people(): Person[] {
  const list: Person[] = [{ name: 'a', age: 1 }, { name: 'b', age: 5 }]
  birthday(list[0])
  return list
}
function byName(list: Person[]): Record<string, Person> {
  const out: Record<string, Person> = {}
  for (const person of list) { out[person.name] = person }
  return out
}
function byKey<K extends PropertyKey>(list: Person[], key: (person: Person) => K): Record<K, Person> {
  const out = {} as Record<K, Person>
  for (const person of list) { out[key(person)] = person }
  return out
}
function first(list: Person[]): Person | undefined { return list[0] }
function pair(list: Person[]): [Person, number] { return [list[1], list.length] }

describe('record deep equality', () => {
  test('T_rec_list', () => { expect(people()).toEqual([{ name: 'a', age: 2 }, { name: 'b', age: 5 }]) })
  test('F_rec_list', () => { expect(people()).toEqual([{ name: 'a', age: 1 }, { name: 'b', age: 5 }]) })
  test('F_rec_list_length', () => { expect(people()).toEqual([{ name: 'a', age: 2 }]) })
  test('T_rec_dict', () => { expect(byName(people())).toEqual({ a: { name: 'a', age: 2 }, b: { name: 'b', age: 5 } }) })
  test('F_rec_dict', () => { expect(byName(people())).toEqual({ a: { name: 'a', age: 2 }, b: { name: 'c', age: 5 } }) })
  test('T_rec_prop_key', () => { expect(byKey(people(), person => person.age)).toEqual({ 2: { name: 'a', age: 2 }, 5: { name: 'b', age: 5 } }) })
  test('F_rec_prop_key', () => { expect(byKey(people(), person => person.age)).toEqual({ 2: { name: 'a', age: 2 }, 5: { name: 'b', age: 6 } }) })
  test('T_rec_optional', () => { expect(first(people())).toEqual({ name: 'a', age: 2 }) })
  test('F_rec_optional', () => { expect(first(people())).toEqual({ name: 'a', age: 9 }) })
  test('T_rec_tuple', () => { expect(pair(people())).toEqual([{ name: 'b', age: 5 }, 2]) })
  test('F_rec_tuple', () => { expect(pair(people())).toEqual([{ name: 'b', age: 6 }, 2]) })
  test('T_rec_same_list_twice', () => { const list = people(); expect(list).toEqual(list) })
  test('T_rec_identity', () => { const list = people(); expect(birthday(list[1])).toBe(list[1]) })
  test('F_rec_identity', () => { const list = people(); const other: Person = { name: 'b', age: 5 }; expect(list[1]).toBe(other) })
  test('F_rec_added_property', () => {
    const list = people()
    const open: any = list[1]
    open.extra = 1
    expect(list).toEqual([{ name: 'a', age: 2 }, { name: 'b', age: 5 }])
  })
})

// Two records of one object-literal type compare property by property at
// their type, keys a callee added through an erased view included.
function tag<T extends object>(target: T): T & { extra: number } {
  return Object.assign(target, { extra: 1 })
}
function grow<T extends Record<PropertyKey, any>, S extends Record<PropertyKey, any>>(target: T, source: S): T & S {
  for (const key of Object.keys(source)) { (target as any)[key] = (source as any)[key] }
  return target as T & S
}

describe('record literal deep equality', () => {
  test('T_lit_same', () => { const p = { name: 'a', age: 1 }; expect(p).toEqual({ name: 'a', age: 1 }) })
  test('F_lit_field', () => { const p = { name: 'a', age: 1 }; expect(p).toEqual({ name: 'a', age: 2 }) })
  test('F_lit_added_key', () => { const p = { name: 'a', age: 1 }; tag(p); expect(p).toEqual({ name: 'a', age: 1 }) })
  test('T_lit_both_added', () => {
    const p = { name: 'a', age: 1 }
    const q = { name: 'a', age: 1 }
    tag(p); tag(q)
    expect(p).toEqual(q)
  })
  test('F_lit_one_added', () => {
    const p = { name: 'a', age: 1 }
    const q = { name: 'a', age: 1 }
    tag(p)
    expect(p).toEqual(q)
  })
  test('T_lit_widened', () => { const p = { a: null, n: 1 }; grow(p, { a: [1, 2] }); expect(p).toEqual({ a: [1, 2], n: 1 }) })
  test('F_lit_widened', () => { const p = { a: null, n: 1 }; grow(p, { a: [1, 2] }); expect(p).toEqual({ a: null, n: 1 }) })
})

// A record whose first fields are optional compares each through its
// presence, at the record's own type.
interface Partial3 { a?: number; b?: string; n: number }
describe('optional-first record deep equality', () => {
  test('T_opt_first', () => { const p: Partial3 = { a: 1, n: 2 }; expect(p).toEqual({ a: 1, n: 2 }) })
  test('F_opt_first', () => { const p: Partial3 = { a: 1, n: 2 }; expect(p).toEqual({ a: 1, b: 'x', n: 2 }) })
  test('F_opt_first_value', () => { const p: Partial3 = { a: 1, b: 'x', n: 2 }; expect(p).toEqual({ a: 1, b: 'y', n: 2 }) })
})
