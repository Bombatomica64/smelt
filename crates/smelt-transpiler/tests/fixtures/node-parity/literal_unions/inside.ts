// Literal unions inside other types: lists, maps, sets, tuples, functions, methods and type arguments.
type Mode = "fast" | "slow";
type Key = "a" | "b" | "c";
interface Opts { modes: Mode[]; by: Map<Mode, number>; pick?: (m: Mode, n: number) => Mode; set: Set<Key>; pair: [Mode, Key] }
const flip = (m: Mode): Mode => (m === "fast" ? "slow" : "fast");
const o: Opts = { modes: ["fast"], by: new Map<Mode, number>([["fast", 1]]), pick: flip, set: new Set<Key>(["a", "b"]), pair: ["slow", "c"] };
o.modes.push("slow", "fast"); o.modes.unshift("slow");
console.log(o.modes.length, o.modes.indexOf("fast"), o.modes.slice(1), o.modes.filter((m) => m === "slow"), o.modes.reverse(), o.modes.concat(["fast"]));
console.log(o.modes.sort(), [...o.modes].sort((a, b) => a.localeCompare(b)), o.modes.join("-"), String(o.modes), `${o.modes}`);
console.log(o.modes.map((m) => m.length), o.modes.map((m, i) => m + i), o.modes.reduce((n, m) => n + m.length, 0), o.modes.find((m) => m === "fast"), o.modes.at(-1), o.modes.pop());
console.log(o.by, o.by.has("slow"), o.by.get("fast"), [...o.by.keys()], [...o.by.entries()], o.by.delete("fast"), o.by.size);
console.log(o.set, o.set.has("c"), [...o.set], o.pair, o.pair[0], o.pick?.("fast", 1));
const [first, key] = o.pair; console.log(first === "slow", key);
for (const m of o.modes) { switch (m) { case "fast": console.log("F"); break; case "slow": console.log("S"); break; } }
const nested: Mode[][] = [["fast"], ["slow", "fast"]]; console.log(nested, nested.flat(), JSON.stringify(nested), nested.map((x) => x.length));
const groups: Record<string, Mode[]> = {}; (groups["x"] ??= []).push("fast"); console.log(groups, Object.values(groups), Object.entries(groups));
const loose: string[] = ["fast", "other"]; const cast = loose as Mode[]; console.log(cast, cast.includes("fast"));
const any: any = { modes: ["odd"] }; const back: { modes: Mode[] } = any; console.log(back.modes[0], back.modes);
abstract class Shape { abstract kind(k: Key): Mode; both(k: Key): Mode[] { return [this.kind(k), flip(this.kind(k))]; } }
class Sq extends Shape { kind(k: Key): Mode { return k === "a" ? "fast" : "slow"; } }
const shapes: Shape[] = [new Sq()]; console.log(shapes.map((s) => s.both("a")), shapes[0]!.kind("b"));
function pickAll<T>(xs: T[], f: (x: T) => boolean): T[] { const out: T[] = []; for (const x of xs) if (f(x)) out.push(x); return out; }
console.log(pickAll(o.modes, (m) => m !== "slow"), pickAll<Mode>(["fast", "slow"], (m) => m === "slow"));
async function all(ms: Mode[]): Promise<Mode[]> { const out: Mode[] = []; for (const m of ms) out.push(await one(m)); return out; }
async function one(m: Mode): Promise<Mode> { return flip(m); }
export const run = (): Promise<void> => all(["fast", "slow"]).then((r) => { console.log(r); return Promise.all(r.map(one)); }).then((r) => console.log(r, r[0]));
const counts = new Map<Key, Mode[]>(); for (const k of ["a", "b", "a"] as Key[]) { const l = counts.get(k); if (l) l.push("slow"); else counts.set(k, ["fast"]); } console.log(counts);
let maybe: Mode[] | undefined; console.log(maybe?.length, maybe?.[0]); maybe = ["slow"]; console.log(maybe[0], maybe.every((m) => m === "slow"), maybe.some((m) => m === "fast"));
