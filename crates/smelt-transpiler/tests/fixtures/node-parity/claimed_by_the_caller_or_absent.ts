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
// What is there, whatever the caller claimed.
const wrong = store?.read<string>("b");
console.log(wrong, typeof wrong, typeof store?.read<string>("b"), { held: store?.read<string>("b") });
function shown(value: string | undefined): string { return value === undefined ? "none" : value.toUpperCase(); }
try { console.log(shown(store?.read<string>("a")), shown(store?.read<string>("none")), shown(store?.read<string>("b"))); } catch (error) { console.log(error instanceof TypeError); }
try { console.log(shown(get<string>("b"))); console.log(shown(get<string>("n"))); } catch (error) { console.log(error instanceof TypeError); }
try { console.log(shown(some<string>("n") ?? undefined)); } catch (error) { console.log(error instanceof TypeError); }
// The type a caller names may have the absence itself, and the claim may be awaited or chosen.
function read<T>(key: string): T { return src[key] as T; }
async function load<T>(key: string): Promise<T> { return src[key] as T; }
async function later(): Promise<void> {
  const own = read<number | undefined>("b");
  const awaited = await load<number | undefined>("b");
  const chosen = get<number>("b") ?? undefined;
  console.log(own, awaited, chosen, typeof own, typeof awaited, typeof chosen);
}
later();
