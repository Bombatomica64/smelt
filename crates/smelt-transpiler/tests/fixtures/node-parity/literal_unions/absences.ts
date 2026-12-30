// A union beside `undefined` and `null`, and what stands in for either.
type Mode = "fast" | "slow";
type Wider = Mode | "off";
function some(n: number): Mode | undefined { return n > 1 ? "fast" : undefined; }
function nul(n: number): Mode | null { return n > 1 ? "slow" : null; }
function wide(n: number): Wider | undefined { return n > 1 ? "off" : undefined; }
function or(n: number): Mode { return some(n) ?? "slow"; }
function wider(n: number): Wider { return some(n) ?? "off"; }
function chain(n: number): Wider { return wide(n) ?? nul(n) ?? some(n) ?? "slow"; }
function still(n: number): Mode | null { return some(n) ?? null; }
function texts(n: number, s: string): string { return some(n) ?? s; }
function dflt(mode: Mode = "slow", w: Wider = mode): string { return `${mode} ${w}`; }
function lor(n: number): Mode { return some(n) || "slow"; }
function options(o: { mode?: Mode } = {}): Mode { const mode = o.mode ?? "fast"; return mode; }
function both(m: Mode | null | undefined): string { return m === null ? "null" : m === undefined ? "undef" : m; }
let g: Mode = "slow";
function assign(m?: Mode): Mode { let k = m; k ??= "fast"; g = k; return g; }
interface Inner { mode: Mode; next?: Inner }
interface Loose { mode: Mode; n: number }
function behind(o?: { mode?: Mode; n: number }): Mode { const picked = o?.mode ?? "slow"; return picked; }
function further(inner?: Inner): Wider | undefined { return inner?.next?.mode; }
function loose(o?: Loose): string { const held = o?.mode; return held === "fast" ? "yes" : `${held}`; }
export function run(): void {
  for (const n of [1, 2]) console.log(or(n), wider(n), chain(n), still(n), texts(n, "txt"), lor(n), both(nul(n)), both(some(n)));
  console.log(dflt(), dflt("fast"), dflt("fast", "off"), dflt(undefined, "off"), options(), options({ mode: "slow" }), assign(), assign("slow"), g);
  console.log(behind(), behind({ n: 1 }), behind({ mode: "fast", n: 1 }), further(), further({ mode: "slow" }), further({ mode: "slow", next: { mode: "fast" } }));
  console.log(loose(), loose({ mode: "fast", n: 1 }), loose({ mode: String(3) as Mode, n: 1 }));
}
