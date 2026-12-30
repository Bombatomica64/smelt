export {};
const src: Record<string, unknown> = { b: "text", n: 5, nested: { q: 1 }, none: null };
function get<T>(k: string): T | undefined { return src[k] as T | undefined; }
function some<T>(k: string): T | null { const v = src[k]; return v === undefined ? null : (v as T); }
const n = get<number>("b"); console.log(n, typeof n, [n]);
const s = some<string>("n"); console.log(s, typeof s);
console.log([get<string>("missing")], get<string>("none"), some<string>("missing"));
if (n !== undefined) console.log({ n });
// A call after `?.` is claimed as one without it.
class Store {
  constructor(private held: Record<string, unknown>) {}
  read<T>(key: string): T { return this.held[key] as T; }
}
const store: Store | undefined = Date.now() > 0 ? new Store({ a: "text", b: 2 }) : undefined;
const gone: Store | undefined = Date.now() < 0 ? new Store({}) : undefined;
console.log(store?.read<string>("a")?.length, store?.read<string>("none"), gone?.read<string>("a") ?? "gone");
const count = store?.read<number>("none");
console.log(count, count === undefined, [store?.read<number>("b"), store?.read<number>("none")]);
