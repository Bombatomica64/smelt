export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
export class Store {
  private held: Json = null;
  readonly log: Json[] = [];
  set(value: Json): this { this.log.push(this.held); this.held = value; return this; }
  get(): Json { return this.held; }
  at(...path: (string | number)[]): Json | undefined {
    let value: Json | undefined = this.held;
    for (const step of path) {
      if (value === null || value === undefined || typeof value !== "object") return undefined;
      value = Array.isArray(value) ? value[step as number] : value[step as string];
    }
    return value;
  }
}
const s = new Store().set({ a: [1, { b: "deep" }] });
console.log(s.at("a", 1, "b"), s.at("a", 0), s.at("z"), s.at("a", 9), s.at("a", 1, "b", "c"));
console.log(s.set([true]).get(), s.log);
export function* leaves(value: Json): Generator<Json> {
  if (Array.isArray(value)) for (const item of value) yield* leaves(item);
  else if (value !== null && typeof value === "object") for (const key in value) yield* leaves(value[key]!);
  else yield value;
}
console.log([...leaves({ a: [1, null], b: { c: "x" } })]);
const merge = (a: Json, b: Json): Json =>
  a !== null && b !== null && typeof a === "object" && typeof b === "object" && !Array.isArray(a) && !Array.isArray(b)
    ? Object.fromEntries([...new Set([...Object.keys(a), ...Object.keys(b)])].map((k) => [k, k in a && k in b ? merge(a[k]!, b[k]!) : (a[k] ?? b[k] ?? null)]))
    : b;
console.log(merge({ x: 1, y: { z: 1 } }, { y: { w: [2] }, v: null }));
const { a, ...rest } = { a: 1, b: [2], c: null } as { [key: string]: Json };
console.log(a, rest, { ...rest, d: [...(rest.b as Json[]), 3] });
async function load(text: string): Promise<Json> { await null; return JSON.parse(text); }
load("[1,{\"k\":[]}]").then((v) => console.log(v, Array.isArray(v) && v.length));
try { const bad: Json = JSON.parse("{"); console.log(bad); } catch (e) { console.log((e as Error).name); }
const text = JSON.stringify({ list: [1, 2], at: undefined, n: NaN } as unknown as Json, (key, value) => (key === "list" ? value.length : value));
console.log(text);
console.log([3, "a", null, [1], { k: 1 }].map((v: Json) => typeof v).join(), structuredClone({ q: [1, [2]] } as Json));
