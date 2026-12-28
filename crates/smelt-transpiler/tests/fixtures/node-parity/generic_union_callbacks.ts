// A step that answers a union of its own type parameter, given to a function whose
// step answers the same union of another.
type Taken<T> = { ends: boolean; has: false } | { ends: boolean; has: true; item: T };
type Taker<T, R = T> = (item: T, at: number, all: readonly T[]) => Taken<R>;
function upTo<S>(count: number): Taker<S> {
  let left = count;
  return (item) => { left -= 1; return { ends: left <= 0, has: true, item }; };
}
function drained<T>(items: readonly T[], take: Taker<T>): T[] {
  const out: T[] = [];
  for (const [at, item] of items.entries()) { const got = take(item, at, items); if (got.has) out.push(got.item); if (got.ends) break; }
  return out;
}
const two: Taker<number> = upTo<number>(2);
console.log(drained([1, 2, 3], two));
// The same step where the items are of no static type.
const loose: any[] = JSON.parse("[4,5,6]");
console.log(drained(loose, upTo<number>(2)), drained(loose, two));
type Named = { name: string };
const first: Taker<Named, string> = (item, at) => at > 0 ? { ends: true, has: false } : { ends: false, has: true, item: item.name };
function mapped<T, R>(items: readonly T[], take: Taker<T, R>): R[] {
  const out: R[] = [];
  for (const [at, item] of items.entries()) { const got = take(item, at, items); if (got.has) out.push(got.item); if (got.ends) break; }
  return out;
}
console.log(mapped([{ name: "a" }, { name: "b" }], first), mapped(loose, (n: number) => ({ ends: false, has: true, item: n + 1 })));
class Pipe<T> {
  constructor(items: readonly T[]) { this.items = items; }
  items: readonly T[];
  run<R>(take: Taker<T, R>): R[] { return mapped(this.items, take); }
}
console.log(new Pipe([{ name: "c" }]).run(first), new Pipe([7, 8, 9]).run(upTo<number>(2)));
