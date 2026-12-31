// What a program does with a text of a literal union.
type Mode = "fast" | "slow" | "very slow";
type Two = "fast" | "slow";
enum Kind { A = "a", B = "b" }
interface Car { mode: Mode; two?: Two | null; kind: Kind; n: number }
function show(c: Car): void { console.log(c, JSON.stringify(c), `${c.mode}-${c.two}`, typeof c.mode, c.mode.length, c.mode.toUpperCase(), String(c.kind), c.kind === Kind.A); }
const c: Car = { mode: "very slow", two: undefined, kind: Kind.B, n: 1 };
show(c); c.two = null; show(c); c.two = "slow"; c.mode = c.two; show(c);
let m: Mode = "fast"; let w: Two = "fast";
console.log(m === w, m < "slow", m > w, [m, w, "very slow"].sort(), { fast: 1, slow: 2, "very slow": 3 }[m], m in { fast: 1 });
m = w; w = m; console.log(m, w);
function next(x: Mode): Mode { switch (x) { case "fast": return "slow"; case "slow": return "very slow"; case "very slow": return "fast"; } }
for (let i = 0; i < 4; i++) { m = next(m); console.log(m); }
function part(x: Mode): number { switch (x) { case "fast": return 1; default: return 0; } }
console.log(part("fast"), part(m));
function opt(x?: Mode | null): string { if (x === undefined) return "u"; if (x === null) return "n"; return x; }
console.log(opt(), opt(null), opt("fast"), [m].at(5) ?? "none");
const by: Record<Mode, number> = { fast: 0, slow: 0, "very slow": 0 }; by[m]++; console.log(by);
const set = new Set<Mode>([m, "fast"]); console.log(set, set.has("slow"), new Map<Mode, number>([[m, 1]]).get(m));
const u: unknown = m; console.log(u === "slow", u);
class Box<T> { constructor(public v: T) {} get(): T { return this.v; } }
const b = new Box<Mode>("slow"); m = b.get(); console.log(m, b);
async function later(x: Mode): Promise<Mode> { await null; return x; }
m = await later("very slow"); console.log(m, structuredClone(c));
function* gen(): Generator<Mode, Two, Mode> { const got: Mode = yield "fast"; console.log("got", got); return "slow"; }
const it = gen(); console.log(it.next(), it.next("very slow"));
const cars: Car[] = [c, { ...c, mode: "fast" }]; console.log(cars.map((x) => x.mode), cars.filter((x) => x.mode === "fast").length, cars.find((x) => x.mode === "very slow")?.mode);
const [first] = cars; const { mode: mm, two = "fast" } = first!; console.log(mm, two, mm.startsWith("s"), mm.split("l"), mm[0], mm == "slow", !mm);
export { next, part, opt };
