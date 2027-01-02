// The object that is handed on, and not a copy of it.
interface AB {
  a: number;
  b: string;
}
const named: AB = { a: 1, b: "one" };
function f(c: boolean) {
  return c ? named : { a: 2, b: "two" };
}
const got = f(true);
got.a = 9;
console.log(named.a, got === named, f(true) === f(true), f(false) === f(false));
const plain = { a: 1, b: "one" };
function g(c: boolean) {
  return c ? plain : { a: 2, b: "two" };
}
const held = g(true);
held.b = "changed";
console.log(plain.b, held === plain);
const rows: AB[] = [named];
const mapped = [0, 1].map((n) => rows[n] ?? { a: n, b: "new" });
mapped[0]!.a = 11;
mapped[1]!.a = 12;
console.log(named.a, mapped[0] === named, rows.length, JSON.stringify(mapped));
const cache = new Map<string, AB>();
function find(key: string) {
  const known = cache.get(key);
  if (known) return known;
  const made = { a: key.length, b: key };
  cache.set(key, made);
  return made;
}
find("k").a = 5;
console.log(find("k").a, find("k") === cache.get("k"), cache.size);
function wrap(c: boolean) {
  return { row: c ? named : { a: 2, b: "two" }, n: 1 };
}
const w = wrap(true);
w.row.a = 20;
console.log(named.a, w.row === named);
export {};
