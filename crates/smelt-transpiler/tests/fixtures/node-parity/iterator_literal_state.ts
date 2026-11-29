// Iterator object literals with state members and methods reading `this`
// (decision A1; docs/design/iterator-protocol.md): the literal is a record
// whose `next`/`return` are bound to it, driven by the protocol adapter.
class Range {
  lo: number;
  hi: number;
  constructor(lo: number, hi: number) { this.lo = lo; this.hi = hi; }
  [Symbol.iterator]() {
    const hi = this.hi;
    return {
      cur: this.lo,
      next() {
        return this.cur < hi ? { value: this.cur++, done: false } : { value: undefined, done: true };
      },
    };
  }
}
const seen: number[] = [];
for (const v of new Range(1, 4)) if (v !== undefined) seen.push(v);
console.log(seen.join(","));

function countdown(from: number): Iterator<number> {
  const it = {
    n: from,
    closed: false,
    next(): IteratorResult<number> {
      if (this.n <= 0) return { value: 0, done: true };
      return { value: this.n--, done: false };
    },
    return(): IteratorResult<number> {
      this.closed = true;
      console.log("closed at", this.n);
      return { value: 0, done: true };
    },
  };
  return it;
}
const it = countdown(5);
console.log(it.next().value, it.next().value);
class Box { [Symbol.iterator](): Iterator<number> { return countdown(3); } }
for (const v of new Box()) { if (v < 2) break; console.log(v); }
console.log([...new Box()].join("|"));

// Destructuring takes what it binds, then closes the iterator.
const [first, second] = new Box();
console.log(first, second);

// Two iterators of one class keep separate state.
const r = new Range(10, 13);
const left = r[Symbol.iterator]();
const right = r[Symbol.iterator]();
left.next();
console.log(left.next().value, right.next().value);
