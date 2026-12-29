// A generic function returned where a step of the caller's own type is asked for.
type Taken<T> = { ends: boolean; has: false } | { ends: boolean; has: true; item: T };
type Taker<T, R = T> = (item: T, at: number, all: readonly T[]) => Taken<R>;
const NOTHING = { ends: true, has: false } as const;
const takesNone = <T>(): Taken<T> => NOTHING;
const takesAll = <T>(item: T) => ({ has: true, item, ends: false }) as const;
function upTo<S>(count: number): Taker<S> {
  if (count <= 0) return takesNone;
  let left = count;
  return (item) => { left -= 1; return { ends: left <= 0, has: true, item }; };
}
function after<S>(count: number): Taker<S> {
  if (count <= 0) return takesAll;
  let left = count;
  return (item) => { if (left > 0) { left -= 1; return { ends: false, has: false }; } return { ends: false, has: true, item }; };
}
function drained<T>(items: readonly T[], take: Taker<T>): T[] {
  const out: T[] = [];
  for (const [at, item] of items.entries()) { const got = take(item, at, items); if (got.has) out.push(got.item); if (got.ends) break; }
  return out;
}
console.log(drained([1, 2, 3], upTo(2)), drained(["a", "b"], upTo(0)), drained([{ a: 1 }, { a: 2 }], after(1)), drained([1, 2], after(0)));
