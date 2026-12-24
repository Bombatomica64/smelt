// An object at a parameter that takes a dictionary, or nothing.
interface Named { a: number; b: number }
type Roles = { admin: string; size: number };

function touch(o?: Record<string, number>): number {
  if (!o) return 0;
  o.extra = 9;
  o.a = 7;
  return Object.keys(o).length;
}
const literal = { a: 1, b: 2 };
console.log(touch(literal), literal.a, Object.keys(literal).join());
const annotated: { a: number; b: number } = { a: 1, b: 2 };
console.log(touch(annotated), annotated.a, Object.keys(annotated).join());
const named: Named = { a: 1, b: 2 };
console.log(touch(named as unknown as Record<string, number>), named.a, Object.keys(named).join());

let kept: Record<string, number> | undefined;
function keep(o: Record<string, number> | undefined): void {
  kept = o;
}
const shared: { a: number; b: number } = { a: 1, b: 2 };
keep(shared);
shared.b = 40;
console.log(kept?.b, Object.is(kept, shared));

function count<K extends string, V>(o: Record<K, V>): number {
  if (!o) return 0;
  return Object.keys(o).length;
}
const roles: Roles = { admin: "jay", size: 3 };
console.log(count(roles));

function invert<K extends string, V extends string>(o: Record<K, V>): Record<V, K> {
  if (!o) return {} as Record<V, K>;
  const keys = Object.keys(o) as K[];
  return keys.reduce((acc, key) => {
    acc[o[key]] = key;
    return acc;
  }, {} as Record<V, K>);
}
const people = { admin: "jay", user: "fey" };
console.log(invert(people), invert(people).jay);

function flip<K extends string, V extends string>(o: Record<K, V>): Record<V, K>;
function flip(o: null | undefined): undefined;
function flip(o: Record<string, string> | null | undefined): Record<string, string> | undefined {
  if (o == null) return undefined;
  const out: Record<string, string> = {};
  for (const key of Object.keys(o)) out[o[key]] = key;
  return out;
}
const pair = { x: "one", y: "two" };
console.log(flip(pair), flip(pair).one);
