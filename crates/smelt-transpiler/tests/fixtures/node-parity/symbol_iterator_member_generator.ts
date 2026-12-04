// A record whose `[Symbol.iterator]` member is declared `() => Iterator<T>`
// built from a value returning a `Generator<T>` (its resume channel differs):
// the literal is the record, and its member views the generator at the
// declared type. Each member call starts a fresh generator.
type Seq = { [Symbol.iterator]: () => Iterator<number> };
let opened = 0;
function* upTo3(): Generator<number> {
  opened++;
  try { yield 1; yield 2; yield 3; } finally { console.log("closed", opened); }
}
const direct: Seq = { [Symbol.iterator]: upTo3 };
const wrapped: Seq = { [Symbol.iterator]: () => upTo3() };
let sum = 0;
for (const x of direct) sum += x;
for (const x of wrapped) { if (x > 2) break; sum += x * 10; }
console.log(sum, opened);
console.log([...direct].join(","), Array.from(wrapped).length);
const it = direct[Symbol.iterator]();
console.log(it.next().value, it.next().value, it.next().done === false, it.next().done);
// A generic consumer reads the record as any `Iterable<T>`.
function total<T>(xs: Iterable<T>, f: (x: T) => number): number {
  let t = 0;
  for (const x of xs) t += f(x);
  return t;
}
console.log(total(wrapped, (x) => x * 2));
