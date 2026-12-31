// What promises, generators, accessors and generic classes give.
type Mode = "fast" | "slow";
const flip = (m: Mode): Mode => (m === "fast" ? "slow" : "fast");
const wait = (m: Mode): Promise<Mode> => new Promise<Mode>((resolve) => { setTimeout(() => resolve(flip(m)), 1); });
async function one(m: Mode): Promise<Mode> { return flip(m); }
export async function run(): Promise<void> {
  const [a, n] = await Promise.all([wait("fast"), Promise.resolve(3)]); console.log(a, n, a === "slow");
  console.log(await Promise.race([wait("slow"), wait("slow")]), await Promise.any([one("fast")]));
  console.log(await wait("fast").finally(() => console.log("done")), await one("slow").catch((): Mode => "slow"));
  const failed = await Promise.reject<Mode>(new Error("no")).catch((e: Error): Mode => { console.log(e.message); return "fast"; }); console.log(failed);
  const all = await Promise.allSettled([one("fast"), wait("slow")]); for (const r of all) if (r.status === "fulfilled") console.log(r.value);
  const later: Promise<Mode>[] = []; for (const m of ["fast", "slow"] as const) later.push(one(m)); console.log(await Promise.all(later));
}
class Dial { constructor(private mode: Mode) {} get now(): Mode { return this.mode; } set now(m: Mode) { this.mode = m; } [Symbol.toPrimitive](hint: "number" | "string" | "default"): string | number { return hint === "number" ? 1 : hint + this.mode; } toJSON(key: string): string { return key + ":" + this.mode; } }
const d = new Dial("fast"); d.now = "slow"; console.log(`${d}`, +d, d + "", d.now, JSON.stringify({ d }));
class Stack<T> { private items: T[] = []; push(x: T): this { this.items.push(x); return this; } peek(): T | undefined { return this.items[this.items.length - 1]; } map<U>(f: (x: T) => U): Stack<U> { const s = new Stack<U>(); for (const x of this.items) s.push(f(x)); return s; } all(): T[] { return this.items; } }
const st = new Stack<Mode>().push("fast").push("slow"); console.log(st.peek() === "slow", st.map(flip).all(), st.map((m) => m.length).all());
const names = new Stack<string>().push("x"); console.log(names.peek());
function* turns(): Generator<Mode, void, unknown> { yield "fast"; yield "slow"; } for (const m of turns()) console.log(m); console.log([...turns()]);
const table: { [k in Mode]: number } = { fast: 1, slow: 2 }; for (const m of ["fast", "slow"] as Mode[]) console.log(table[m]);
const handlers: Record<string, (m: Mode) => Mode> = { flip, same: (m) => m }; console.log(handlers["flip"]!("fast"), handlers["same"]!("fast"));
const sorted: { mode: Mode; n: number }[] = [{ mode: "slow", n: 1 }, { mode: "fast", n: 2 }]; sorted.sort((a, b) => (a.mode < b.mode ? -1 : a.mode > b.mode ? 1 : 0)); console.log(sorted, Object.keys(sorted[0]!), { ...sorted[0]!, mode: "slow" as Mode });
const parse = (s: string): Mode | undefined => (s === "fast" || s === "slow" ? s : undefined); console.log(parse("fast"), parse("zzz"), ["a", "slow"].map(parse));
