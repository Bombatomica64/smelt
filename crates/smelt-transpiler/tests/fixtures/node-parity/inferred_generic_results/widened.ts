// A result seen at a wider type, and written through it.
function pair<A, B>(a: A, b: B) {
  return { a, b };
}
const made = pair(1, 2);
const p: { a: unknown } = made;
p.a = "wide";
console.log(made, p === made, JSON.stringify(made), typeof p.a);
const q: { a: unknown } = pair(1, 2);
q.a = [1];
console.log(q, JSON.stringify(q));
const all: { a: unknown; b: unknown }[] = [pair(1, "x"), pair("y", true)];
all[0]!.b = null;
console.log(JSON.stringify(all));
const r = pair<number | string, number>(1, 2);
r.a = "s";
console.log(r);
const any: any = pair(1, 2);
any.c = 3;
delete any.a;
console.log(any, Object.keys(any).join());
export {};
