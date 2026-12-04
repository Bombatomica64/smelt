// A value's last read moves it instead of copying it (`MoveOnLastUse`, and the
// emitter honouring `move`). Every shape below has a read that LOOKS final on
// one path while another path (a loop back-edge, a catch or finally block, a
// later call of a closure, a generator resumed by `throw`, an alias) still
// reads the value. Each line is diffed against Node: a wrong move is either a
// Rust compile error (use after move) or a changed value here.

// Loop back-edge: `acc` is read at the end of one iteration and again by the next.
let acc: string[] = []
for (let i = 0; i < 3; i++) {
  const next = [...acc, `i${i}`]
  acc = next
}
console.log(acc.join(','))

// A value read in the loop body after its "last" textual use in the header.
const words = ['a', 'bb', 'ccc']
let longest = ''
for (const w of words) {
  if (w.length > longest.length) longest = w
}
console.log(longest, words.length)

// Captured, then used after the closure is created and called twice.
const label = 'tag'
const tagged = (n: number): string => `${label}-${n}`
console.log(tagged(1), tagged(2), label)

// A closure's own temporaries: fresh per call, so each call moves its own.
const shout = (s: string): string => {
  const upper = s.toUpperCase()
  const marked = upper + '!'
  return marked
}
console.log(shout('hi'), shout('yo'))

// A closure capture read twice inside one call and across calls.
let counter = 0
const bump = (): number => {
  counter = counter + 1
  return counter + counter
}
console.log(bump(), bump(), counter)

// Read in `finally` after the try body's last read.
function withFinally(xs: number[]): number {
  const copy = [...xs]
  try {
    copy.push(4)
    return copy.length
  } finally {
    console.log('finally', copy.join('|'))
  }
}
console.log(withFinally([1, 2]))

// `xs = grow(xs)` inside `try`: when `grow` throws, `catch` reads the old `xs`.
function grow(a: number[]): number[] {
  if (a.length > 1) {
    throw new Error('too big')
  }
  return [...a, a.length]
}
let xs: number[] = [7]
try {
  xs = grow(xs)
  xs = grow(xs)
} catch (e) {
  console.log('caught', xs.join(','), (e as Error).message)
}

// Generator: after `log(s)` the normal path never reads `s`, but `throw()`
// resumes in `catch`, which does.
function* gen(): Generator<number> {
  const s: string[] = ['g']
  try {
    console.log('before', s.length)
    yield 1
    yield 2
  } catch (e) {
    console.log('gen caught', s.join(''))
  }
}
const it = gen()
console.log(it.next().value)
console.log(JSON.stringify(it.throw(new Error('stop'))))

// Async: a value read on both sides of an `await`.
async function twice(name: string): Promise<string> {
  const parts = [name]
  const first = await Promise.resolve(parts.length)
  parts.push(String(first))
  const second = await Promise.resolve(parts.join('+'))
  return second + parts.length
}

// Short-circuit: the right side only runs when the left is truthy.
function pick(a: string | undefined, b: string): string {
  const chosen = (a && a.length > 1 && a) || b
  return chosen + (a ?? '?')
}
console.log(pick('xy', 'z'), pick(undefined, 'z'), pick('x', 'z'))

// Switch fallthrough: `msg` is read by two consecutive cases.
function describe(n: number): string {
  let msg = 'n'
  let out = ''
  switch (n) {
    case 1:
      out += msg
    // falls through
    case 2:
      out += msg + msg
      break
    default:
      out = 'other'
  }
  return out
}
console.log(describe(1), describe(2), describe(3))

// Aliasing through a field and an element: the copy shares the object.
interface Box {
  items: string[]
  name: string
}
const box: Box = { items: ['p'], name: 'box' }
const alias = box
alias.items.push('q')
const holder = [box]
holder[0].name = 'renamed'
console.log(box.items.join(''), box.name, alias.name)

// `this` read after a method passes it on.
class Node2 {
  value: string
  next: Node2 | undefined
  constructor(value: string) {
    this.value = value
    this.next = undefined
  }
  link(other: Node2): Node2 {
    other.next = this
    return this
  }
  describe(): string {
    const self = this
    return self.value + (self.next ? '>' + self.next.value : '')
  }
}
const n1 = new Node2('a')
const n2 = new Node2('b')
console.log(n1.link(n2).value, n2.describe(), n1.describe())

// Narrowing: the presence test borrows, the narrowed read is the last use.
function lengthOf(maybe: string[] | undefined): number {
  const local = maybe
  if (local === undefined) {
    return -1
  }
  return local.length
}
function firstOr(values: (string | undefined)[]): string {
  let out = ''
  for (const v of values) {
    if (v !== undefined) {
      out += v
    }
    if (v !== undefined && v.length > 1) {
      out += v.toUpperCase()
    }
  }
  return out
}
console.log(lengthOf(['a', 'b']), lengthOf(undefined), firstOr(['ab', undefined, 'c']))

// A map handle read after being passed to a function that stores it.
const registry = new Map<string, number[]>()
function remember(key: string, list: number[]): number[] {
  registry.set(key, list)
  return list
}
const stored = remember('k', [1])
stored.push(2)
console.log(registry.get('k')?.join(','), stored.length)

twice('t').then((value) => console.log('async', value))
