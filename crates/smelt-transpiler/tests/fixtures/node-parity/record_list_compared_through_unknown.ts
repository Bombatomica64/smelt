// Lists handed on in `...args: unknown[]` and narrowed inside, with the
// comparator that reads an element of each: one of records, one of numbers.
interface Person {
  id: number
  name: string
}

function matching(...args: readonly unknown[]): unknown[] {
  const items = args[0] as unknown[]
  const others = args[1] as unknown[]
  const same = args[2] as (a: unknown, b: unknown) => boolean
  const found: unknown[] = []
  for (const item of items) {
    if (others.some((other) => same(item, other))) found.push(item)
  }
  return found
}

function append(xs: unknown[], x: unknown): void {
  xs.push(x)
}

const source: Person[] = [
  { id: 1, name: 'Ryan' },
  { id: 3, name: 'Emma' },
]
const none: Person[] = []
const sameId = (a: unknown, b: unknown): boolean => (a as Person).id === b

console.log(JSON.stringify(matching(source, [3, 5], sameId)))
console.log(JSON.stringify(matching(none, [3, 5], sameId)))
append(source, { id: 5, name: 'Bo' })
console.log(source.length, source[2].name, JSON.stringify(matching(source, [3, 5], sameId)))
