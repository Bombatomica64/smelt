// Record lists inside values an `unknown` parameter walks: the callee narrows
// each one to a list, which links it to the caller's. A record has no empty
// value, so the link may not ask for one.
interface User {
  id: number
  name: string
}
interface Team {
  team: { users: User[]; empty: User[] }
}

function renameKeys(value: unknown): unknown {
  if (Array.isArray(value)) return value.map((item) => renameKeys(item))
  if (typeof value === 'object' && value !== null) {
    const result: Record<string, unknown> = {}
    for (const [key, held] of Object.entries(value)) result[key.toUpperCase()] = renameKeys(held)
    return result
  }
  return value
}

function deepMerge(target: Record<string, unknown>, source: Record<string, unknown>): Record<string, unknown> {
  const merged: Record<string, unknown> = { ...target }
  for (const [key, held] of Object.entries(source)) {
    const before = merged[key]
    if (Array.isArray(held) && Array.isArray(before)) merged[key] = [...before, ...held]
    else merged[key] = held
  }
  return merged
}

function append(xs: unknown[], x: unknown): void {
  xs.push(x)
}

const users: User[] = [
  { id: 1, name: 'ann' },
  { id: 2, name: 'bo' },
]
console.log(JSON.stringify(renameKeys(users)))
const team: Team = { team: { users, empty: [] } }
console.log(JSON.stringify(renameKeys(team)))
const more: User[] = [{ id: 3, name: 'di' }]
console.log(JSON.stringify(deepMerge({ users, n: 1 }, { users: more, m: 2 })))
append(users, { id: 4, name: 'cy' })
console.log(users.length, users[2].name, JSON.stringify(renameKeys(users)))
