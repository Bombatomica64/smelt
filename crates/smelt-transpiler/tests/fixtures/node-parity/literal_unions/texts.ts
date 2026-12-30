// Where a union meets something else: classes, lists, casts, generics, `any`.
type Mode = "fast" | "slow";
type Sign = "<" | "<=" | "" | "a-b" | "a_b" | "self" | "Self" | "1st" | "é";
type Kind = "circle" | "square";
interface Shape { kind: Kind; size: number }
class Box {
  mode: Mode = "fast";
  constructor(mode: Mode) { this.mode = mode; }
  flip(): Mode { this.mode = this.mode === "fast" ? "slow" : "fast"; return this.mode; }
  static of(mode: Mode): Box { return new Box(mode); }
}
function sign(s: Sign): number {
  switch (s) {
    case "<": return 1;
    case "<=": return 2;
    case "": return 3;
    case "self": return 4;
    case "Self": return 5;
    case "é": return 6;
    default: return 7;
  }
}
function opt(mode?: Mode, other: Mode = "slow"): string {
  if (mode === undefined) return "none " + other;
  return mode + " " + other;
}
function orNull(n: number): Mode | null { return n > 1 ? "fast" : n > 0 ? "slow" : null; }
function mixed(n: number): Mode | number { return n > 1 ? "fast" : n; }
function same<T>(value: T): T { return value; }
function cast<T>(value: unknown): T { return value as T; }
function pick<T extends string>(items: T[], at: number): T { return items[at]!; }
async function later(mode: Mode): Promise<Mode> { await null; return mode === "fast" ? "slow" : "fast"; }
function* all(): Generator<Mode> { yield "fast"; const m: Mode = "slow"; yield m; }
function rest(...modes: Mode[]): number { let n = 0; for (const m of modes) if (m === "fast") n++; return n; }
function area(shape: Shape): number { switch (shape.kind) { case "circle": return 3 * shape.size; case "square": return shape.size ** 2; } }
function fail(mode: Mode): Mode { if (mode === "slow") throw new Error("no " + mode); return mode; }
function guard(text: string): text is Mode { return text === "fast" || text === "slow"; }
let last: Mode | null = null;
export async function run(): Promise<void> {
  const signs: Sign[] = ["<", "<=", "", "a-b", "a_b", "self", "Self", "1st", "é"];
  console.log(signs.map(sign).join(","), signs);
  for (const s of signs) { const t: Sign = s; if (t) console.log(t, sign(t)); else console.log("empty"); }
  console.log(opt(), opt("fast"), opt("slow", "fast"), opt(undefined, "fast"));
  let n: Mode | null = orNull(0);
  console.log(n, n === null, n ?? "slow", orNull(1), orNull(2) === "fast");
  n = orNull(2);
  if (n !== null) { const kept: Mode = n; last = kept; console.log(kept.length, last); }
  console.log(mixed(2), mixed(1), typeof mixed(2));
  const a: Mode = same<Mode>("fast"); const b: Mode = cast<Mode>("other"); const c: Mode = pick<Mode>(["fast", "slow"], 1);
  console.log(a, b, b === "fast", c);
  const l = await later("fast"); console.log(l, await later(l));
  for (const m of all()) console.log(m);
  console.log(rest("fast", "slow", "fast"), area({ kind: "circle", size: 2 }), area({ kind: "square", size: 3 }));
  try { console.log(fail("fast")); fail("slow"); } catch (e) { console.log((e as Error).message); }
  const box = Box.of("fast"); console.log(box.flip(), box.mode, box.flip(), JSON.stringify(box));
  const counts = new Map<Mode, number>(); for (const m of ["fast", "slow", "fast"] as Mode[]) counts.set(m, (counts.get(m) ?? 0) + 1);
  console.log(counts, [...counts.keys()]);
  const names: Record<Mode, string> = { fast: "F", slow: "S" }; const key: Mode = "slow"; console.log(names[key]);
  const raw: string = ["fast", "x"][0]!; if (guard(raw)) { const m: Mode = raw; console.log(m === "fast", m); }
  const parsed = JSON.parse('"weird"') as Mode; const p2: Mode = parsed; console.log(p2, p2 === "fast");
  const flip = (m: Mode): Mode => (m === "fast" ? "slow" : "fast"); console.log(flip("fast"), ["fast", "slow"].map((m) => flip(m as Mode)));
  let i = 0; let m: Mode = "fast"; while (i++ < 3) { m = flip(m); } console.log(m, `${m}!`, m + m, m.toUpperCase(), m.includes("o"));
  const { mode: d }: { mode: Mode } = { mode: flip("fast") }; const [e]: [Mode] = [flip("slow")]; console.log(d, e, d === e, d > e);
}
