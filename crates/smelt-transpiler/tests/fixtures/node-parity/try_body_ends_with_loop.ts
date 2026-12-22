// A `try` in a loop whose body can end by starting the next iteration, with a
// `catch` several calls share. Only a throw may run the `catch`.
function limit(n: number): number {
  return n
}
function risky(n: number): number {
  if (n === 13) throw new Error('thirteen')
  return n
}

function endsWithFor(rounds: number, bad: number): string {
  let out = ''
  for (let r = 0; r < rounds; r++) {
    try {
      for (let i = 0; i < limit(3); i++) out += risky(i + r === bad ? 13 : i)
    } catch {
      return `${out} caught`
    }
  }
  return out
}

function endsWithWhile(rounds: number, bad: number): string {
  let out = ''
  let r = 0
  while (r < rounds) {
    r++
    try {
      let left = 2
      while (limit(left) > 0) {
        out += risky(left + r === bad ? 13 : left)
        left--
      }
    } catch {
      out += '!'
      break
    }
  }
  return out
}

function endsWithForOf(rounds: number, bad: number): string {
  let out = ''
  for (const r of [1, 2, 3].slice(0, rounds)) {
    try {
      for (const x of [10, 11]) {
        out += limit(x)
        out += risky(x + r === bad ? 13 : r)
      }
    } catch {
      return `${out} caught`
    }
  }
  return out
}

function endsWithDoWhile(rounds: number): string {
  let out = ''
  for (let r = 0; r < rounds; r++) {
    try {
      let i = 0
      do {
        out += risky(i)
        i++
      } while (i < limit(2))
    } catch {
      return 'caught'
    }
  }
  return out
}

function leavesByLabel(rounds: number): string {
  let out = ''
  outer: for (let r = 0; r < rounds; r++) {
    try {
      for (let i = 0; i < limit(4); i++) {
        if (r === 1 && i === 1) continue outer
        if (r === 3) break outer
        out += risky(i)
      }
    } catch {
      return 'caught'
    }
    out += ';'
  }
  return out
}

function labelledAtEnd(rounds: number): string {
  let out = ''
  outer: for (let r = 0; r < rounds; r++) {
    try {
      for (let i = 0; i < limit(4); i++) {
        if (i > r) continue outer
        out += risky(i)
      }
    } catch {
      return 'caught'
    }
  }
  return out
}

function withFinally(rounds: number, bad: number): string {
  let out = ''
  for (let r = 0; r < rounds; r++) {
    try {
      for (let i = 0; i < limit(2); i++) out += risky(i + r === bad ? 13 : i)
    } catch {
      out += 'c'
    } finally {
      for (let i = 0; i < limit(1); i++) out += 'f'
    }
  }
  return out
}

function loopInCatch(rounds: number): string {
  let out = ''
  for (let r = 0; r < rounds; r++) {
    try {
      out += risky(r)
      out += risky(r === 1 ? 13 : r)
    } catch {
      for (let i = 0; i < limit(2); i++) out += 'c'
      continue
    }
    out += ';'
  }
  return out
}

function nested(rounds: number): string {
  let out = ''
  for (let r = 0; r < rounds; r++) {
    try {
      try {
        for (let i = 0; i < limit(2); i++) out += risky(i + r === 2 ? 13 : i)
      } catch {
        for (let i = 0; i < limit(2); i++) out += risky(i + r === 3 ? 13 : 7)
      }
    } catch {
      out += 'outer'
    }
  }
  return out
}

function inClosure(rounds: number, bad: number): string {
  return [1, 2]
    .map((k) => {
      let total = 0
      for (let r = 0; r < rounds; r++) {
        try {
          for (let i = 0; i < limit(3); i++) total += risky(i + r === bad ? 13 : k)
        } catch {
          return -total
        }
      }
      return total
    })
    .join(',')
}

async function later(n: number): Promise<number> {
  return risky(n)
}

async function inAsync(rounds: number, bad: number): Promise<string> {
  let out = ''
  for (let r = 0; r < rounds; r++) {
    try {
      for (let i = 0; i < (await later(3)); i++) out += await later(i + r === bad ? 13 : i)
    } catch {
      return `${out} caught`
    }
  }
  return out
}

console.log(endsWithFor(3, -1), endsWithFor(3, 3))
console.log(endsWithWhile(3, -1), endsWithWhile(3, 4))
console.log(endsWithForOf(3, -1), endsWithForOf(3, 12))
console.log(endsWithDoWhile(2))
console.log(leavesByLabel(5))
console.log(labelledAtEnd(3))
console.log(withFinally(2, -1), withFinally(2, 1))
console.log(loopInCatch(3))
console.log(nested(3))
console.log(inClosure(2, -1), inClosure(2, 2))
console.log(await inAsync(2, -1), await inAsync(2, 2))
