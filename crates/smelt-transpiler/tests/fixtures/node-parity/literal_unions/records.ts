// Properties of records: each has one more way in or out than a plain read or write.
type Mode = "fast" | "slow";
interface Vals { a: Mode; b: Mode }
const vals: Vals = { a: "fast", b: "slow" };
console.log(Object.values(vals), Object.keys(vals), Object.entries(vals));
interface Copied { mode: Mode; n: number }
const copied: Copied = { mode: "slow", n: 1 };
const dict: Record<string, string | number> = { ...copied, z: 2 };
console.log(dict, structuredClone(copied), Object.assign({}, copied));
interface Assigned { mode: Mode; n: number; q: string }
const assigned: Assigned = { mode: "slow", n: 1, q: "q" };
Object.assign(assigned, { mode: "weird" });
console.log(assigned.mode, assigned);
interface AnyWrite { mode: Mode; anyw: number }
const anyWrite: AnyWrite = { mode: "slow", anyw: 1 };
(anyWrite as any).mode = "other";
console.log(anyWrite.mode, anyWrite.mode === "fast");
interface Parsed { mode: Mode; parsed: boolean }
const parsed = JSON.parse('{"mode":"fast","parsed":true}') as Parsed;
console.log(parsed.mode, parsed);
interface Keyed { mode: Mode; keyed: Mode }
const keyed: Keyed = { mode: "slow", keyed: "fast" };
function put(k: keyof Keyed, v: string): void { keyed[k] = v as Mode; }
put("mode", "far"); console.log(keyed.mode, keyed["keyed"]);
interface Wide { mode: string; w: number }
interface Narrow { mode: Mode; w: number }
function broaden(it: Wide): void { it.mode = "wide"; }
const narrow: Narrow = { mode: "slow", w: 1 }; broaden(narrow); console.log(narrow.mode, narrow);
interface Cast { mode: Mode; cast: number }
const cast: Cast = { mode: "gone" as Mode, cast: 1 }; console.log(cast.mode);
interface Opt { mode?: Mode; nul: Mode | null; opt: number }
const opts: Opt[] = [{ nul: null, opt: 1 }, { mode: "fast", nul: "slow", opt: 2 }];
for (const o of opts) { console.log(o.mode, o.nul, o.mode ?? "none", o, "mode" in o); }
opts[1]!.mode = undefined; console.log(opts[1]);
class Late { mode!: Mode; other: Mode | undefined; get twice(): Mode { return this.other ?? "slow"; } }
const late = new Late(); console.log(late.other, late.twice); late.mode = "fast"; console.log(late);
class Prop { constructor(public mode: Mode, readonly speed: Mode = "slow") {} }
const prop = new Prop("fast"); console.log(prop.mode, prop.speed, prop);
interface HasMode { mode: Mode; tag: number }
class Impl implements HasMode { mode: Mode = "slow"; tag = 1; }
class Getter implements HasMode { get mode(): Mode { return "fast"; } set mode(v: Mode) { console.log("set", v); } tag = 2; }
const both: HasMode[] = [new Impl(), new Getter()];
for (const it of both) { it.mode = "slow"; console.log(it.mode); }
function pick<T>(items: T[], at: number): T { return items[at]!; }
interface Gen { mode: Mode; gen: number }
const gens: Gen[] = [{ mode: "slow", gen: 2 }, { mode: "fast", gen: 1 }];
console.log(pick(gens, 1).mode, gens.sort((x, y) => x.mode.localeCompare(y.mode)).map((g) => g.mode.toUpperCase()));
const state: { mode: Mode; count: number } = { mode: "fast", count: 0 };
function tick(): void { state.mode = state.mode === "fast" ? "slow" : "fast"; state.count++; }
tick(); console.log(state.mode, state); tick(); console.log(`${state.mode}!`, state.mode.length);
const { mode: m2, ...rest } = state; console.log(m2, rest);
const nested = { inner: { mode: "slow" as Mode, deep: 1 } }; nested.inner.mode = "fast"; console.log(nested);
const byMode = new Map<Mode, Gen[]>(); for (const g of gens) { const l = byMode.get(g.mode) ?? []; l.push(g); byMode.set(g.mode, l); }
console.log(byMode);
