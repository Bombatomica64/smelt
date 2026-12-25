// A required property holding `undefined` is a key of its object.
type R = { a: number | undefined; b: string | null; c?: number };
interface I { a: number | undefined; z?: number }
interface J extends I { own: string | undefined }
const lacking: R = { a: undefined, b: null };
const i: I = { a: undefined };
const j: J = { a: undefined, own: undefined };
class C { a: number | undefined; b?: string; c = 1; constructor(n?: number) { this.a = n; } }
const c = new C();
console.log(lacking, i, j, c);
console.log([lacking], { in: i });
console.log(Object.keys(lacking), Object.keys(i), Object.keys(j), Object.keys(c));
console.log(Object.values(lacking), Object.entries(i));
console.log("a" in lacking, "c" in lacking, "a" in i, "z" in i, "own" in j, "a" in c);
console.log(JSON.stringify(lacking), JSON.stringify([i, j]));
const s = { ...lacking }; console.log(s, Object.keys(s));
const t = { ...i, z: undefined }; console.log(t);
for (const k in lacking) console.log("key", k);
const u: unknown = lacking; console.log(u, Object.keys(u as object));
console.log(Object.hasOwn(lacking, "a"), lacking.hasOwnProperty("a"), lacking.hasOwnProperty("c"));
const copy = Object.assign({}, i); console.log(copy);
const make = (n?: number): R => ({ a: n, b: null }); console.log(make(), make(2));
const list: I[] = [{ a: undefined }, { a: 1 }]; console.log(list, list.map((x) => Object.keys(x).length));
const nullish: { a: number | null | undefined } = { a: undefined }; console.log(nullish, Object.keys(nullish));
i.a = 3; console.log(i, Object.keys(i)); i.a = undefined; console.log(i, Object.keys(i));
const cl = structuredClone(lacking); console.log(cl, Object.keys(cl));
const { a, ...rest } = lacking; console.log(a, rest);
const g = <T extends object>(o: T) => Object.keys(o); console.log(g(lacking), g(i));
