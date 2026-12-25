// The key of an element read or write moves at its last use, and a key that
// only looks final does not: a later turn, a handler, a `finally`, a closure or
// a second read in the same statement still has it.

function key(n: number): string {
  return `k${n}`
}

function put(r: Record<string, string>, n: number): string {
  const k = key(n)
  r[k] = 'put'
  return Object.keys(r).join(',')
}
console.log(put({ a: 'x' }, 1), put({}, 2))

function read(r: Record<string, string>, k: string): string {
  return r[k] ?? 'none'
}
console.log(read({ k1: 'one' }, 'k1'), read({}, 'k1'))

// The key is the value too.
function itself(r: Record<string, string>, k: string): string {
  r[k] = k
  return JSON.stringify(r)
}
console.log(itself({}, 'self'))

// A read and a write of one entry, each with the key.
function count(words: string[]): string {
  const seen: Record<string, number> = {}
  for (const w of words) {
    seen[w] = (seen[w] ?? 0) + 1
  }
  return JSON.stringify(seen)
}
console.log(count(['a', 'b', 'a']))

function group(words: string[]): string {
  const by: Record<string, string[]> = {}
  for (const w of words) {
    const first = w.charAt(0)
    if (!by[first]) by[first] = []
    by[first].push(w)
  }
  return JSON.stringify(by)
}
console.log(group(['ab', 'b', 'ac']))

// Every turn reads the same key.
function again(r: Record<string, string>, k: string, n: number): string {
  let out = ''
  for (let i = 0; i < n; i++) {
    out = out + r[k]
    r[k] = `${i}`
  }
  return out
}
console.log(again({ z: '-' }, 'z', 3))

function fail(r: Record<string, string>): void {
  throw new Error(`has ${Object.keys(r).length}`)
}

function caught(r: Record<string, string>, k: string): string {
  try {
    r[k] = 'v'
    fail(r)
  } catch (e) {
    return `${k} ${(e as Error).message}`
  }
  return 'no'
}
console.log(caught({}, 'c'))

function lastly(r: Record<string, string>, k: string): string {
  try {
    r[k] = 'v'
    return r[k]
  } finally {
    console.log('finally', k)
  }
}
console.log(lastly({}, 'f'))

// The closure still has the key after the write.
function captured(r: Record<string, string>, n: number): () => string {
  const k = key(n)
  const g = () => `${k}!`
  r[k] = g()
  return () => g() + r[k]
}
console.log(captured({}, 7)())

// An object key, a union key and a symbol key.
const tags = new Map<object, string>()
const holder = { id: 1 }
tags.set(holder, 'held')
console.log(tags.get(holder))

function either(r: Record<string, string>, k: string | number): string {
  r[k] = 'either'
  return Object.keys(r).join()
}
console.log(either({}, 5), either({}, 'five'))

const sym = Symbol('s')
function bySymbol(r: Record<symbol, string>, k: symbol): string {
  return r[k]
}
console.log(bySymbol({ [sym]: 'sym' }, sym))

function dynamic(o: any, k: any): string {
  const v = o[k]
  o[k] = 'set'
  return `${v} ${o[k]}`
}
console.log(dynamic({ d: 1 }, 'd'), dynamic([4, 5], 1))

// An element of a list still looked at when the list is read for the last time.
class Item {
  n: number
  constructor(n: number) {
    this.n = n
  }
}
function viewed(items: Item[], i: number): string {
  const item = items[i]
  const all = items
  all.push(new Item(9))
  item.n = item.n + 1
  return `${item.n} ${all.length} ${all[i].n}`
}
console.log(viewed([new Item(1), new Item(2)], 1))

// The call writes the variable it is given.
function given(): string {
  let s = 'a'
  const step = (x: string): string => {
    s = 'b'
    return x
  }
  const out = step(s)
  return out + s
}
console.log(given())
