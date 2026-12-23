function list(): number { let xs = [1, 2, 3]; let s = 0; for (const x of xs) { xs = [100]; s += x; } return s; }
function grown(): number { let xs = [1, 2, 3]; let s = 0; for (const x of xs) { if (x === 1) xs = [...xs, 100]; s += x; } return s; }
function pushed(): string { const xs = [1, 2]; let o = ""; for (const x of xs) { o += x; if (xs.length < 5) xs.push(x + 10); } return o; }
function pushedThenReplaced(): string { let xs = [1, 2]; let o = ""; for (const x of xs) { o += x + ","; if (x === 1) xs.push(7); if (x === 2) { xs[2] = 8; xs = [9]; xs.push(10); } } return o + "|" + xs.join(); }
function alias(ys: number[]): string { let xs = ys; let o = ""; for (const x of xs) { o += x; if (x === 1) { xs = []; ys.push(5); } } return o + "|" + xs.length + ys.length; }
function levels(adj: number[][]): string {
  let level = [0]; const seen = new Set([0]); let o = "";
  while (level.length > 0) {
    const next: number[] = [];
    for (const v of level) { o += v; for (const w of adj[v]) { if (!seen.has(w)) { seen.add(w); next.push(w); } } }
    level = next;
  }
  return o;
}
function inside(adj: number[][]): string { let level = [0]; const seen = new Set([0]); let o = ""; let next: number[] = []; for (const v of level) { o += v; for (const w of adj[v]) { if (!seen.has(w)) { seen.add(w); next.push(w); } } level = next; next = []; } return o + "|" + level.join(); }
function maps(): number { let mp = new Map([["a", 1], ["b", 2]]); let s = 0; for (const [k, v] of mp) { mp = new Map([["z", 50]]); s += v; } return s; }
function mapViews(): string { let mp = new Map([["a", 1], ["b", 2]]); let o = ""; for (const [k, v] of mp.entries()) { mp = new Map([["z", 50]]); o += k + v; } mp = new Map([["a", 1], ["b", 2]]); for (const k of mp.keys()) { mp = new Map(); o += k; } mp = new Map([["a", 1], ["b", 2]]); for (const v of mp.values()) { mp = new Map(); o += v; } return o; }
function sets(): number { let q = new Set([1, 2, 3]); let s = 0; for (const v of q) { q = new Set([9]); s += v; } return s; }
function setGrows(): number { let q = new Set([1, 2]); const first = q; let s = 0; for (const v of q) { q = new Set([9]); if (v < 3) first.add(v + 2); s += v; } return s; }
function text(): string { let t = "abc"; let o = ""; for (const c of t) { t = "z"; o += c; } return o + t; }
function entries(): string { let xs = ["a", "b"]; let o = ""; for (const [i, x] of xs.entries()) { xs = ["z"]; o += i + x; } return o; }
function keys(): string { let r: Record<string, number> = { a: 1, b: 2 }; let o = ""; for (const k in r) { r = { z: 1 }; o += k; } for (const k in r) { o += k + r[k]; } return o; }
function field(): string { const h = { items: [1, 2, 3] }; let o = ""; for (const x of h.items) { h.items = [9]; o += x; } return o; }
class Queue { items = [1, 2, 3]; run(): string { let o = ""; for (const x of this.items) { this.items = []; o += x; } return o; } }
let shared = [1, 2, 3];
function global(): string { let o = ""; for (const x of shared) { shared = [7]; o += x; } return o; }
function each(): string { let xs = [1, 2, 3]; let o = ""; xs.forEach((x) => { xs = [7]; o += x; }); return o; }
function narrowed(xs: number[] | null): string { let o = ""; if (xs !== null) { for (const x of xs) { xs = null; o += x; } } return o; }
function param(xs: number[] = [4, 5]): string { let o = ""; for (const x of xs) { xs = xs.slice(1); o += x; } return o + xs.length; }
function byClosure(): string { let xs = [1, 2, 3]; const clear = () => { xs = []; }; let o = ""; for (const x of xs) { clear(); o += x; } return o; }
function inCondition(): string { let xs = [1, 2]; let o = ""; for (const x of xs) { if ((xs = [5]).length === 1) o += x; } return o; }
function nested(): string { let xs = [1, 2]; let o = ""; for (const a of xs) { for (const b of xs) { xs = [3, 4]; o += `${a}${b} `; } } return o; }
function tuple(): string { let t: [number, number] = [1, 2]; let o = ""; for (const x of t) { t = [8, 9]; o += x; } return o; }
function mixed(): string { let t: [number, string] = [1, "b"]; let o = ""; for (const x of t) { t = [8, "y"]; o += x; } return o; }
function swap(): string { let xs = [1, 2]; let ys = [3]; let o = ""; for (const x of xs) { [xs, ys] = [ys, xs]; o += x; } return o + xs.length; }
function unwinding(): string { let xs = [1, 2, 3]; let o = ""; for (const x of xs) { try { if (x === 2) throw new Error("e"); xs = [0]; } catch { xs = []; } finally { o += x; } } return o + xs.length; }
function updated(): string { let xs = [1, 2, 3]; let o = ""; for (const x of xs) { for (let i = 0; i < 2; xs = [i], i++) { o += x; } } return o; }
function spread(): string { let xs = [1, 2]; const ys = [...xs, ...(xs = [3]), ...xs]; let [a, b] = xs = [4, 5]; [a, b] = [b, a]; return ys.join() + a + b; }
function typed(): number { let xs = new Uint8Array([1, 2, 3]); let s = 0; for (const x of xs) { xs = new Uint8Array(1); s += x; } return s; }
async function awaited(): Promise<string> { let xs = [1, 2, 3]; let o = ""; for (const x of xs) { xs = await Promise.resolve([9]); o += x; } return o; }
function* gen(): Generator<number> { let xs = [1, 2, 3]; for (const x of xs) { xs = []; yield x; } }
let top = [1, 2, 3]; let topOut = ""; for (const x of top) { top = [0]; topOut += x; }
console.log(list(), grown(), pushed(), pushedThenReplaced(), alias([1, 2]));
console.log(levels([[1, 2], [3], [], []]), inside([[1, 2], [], []]));
console.log(maps(), mapViews(), sets(), setGrows(), text(), entries(), keys());
console.log(field(), new Queue().run(), global(), each(), narrowed([1, 2]), param(), byClosure());
console.log(inCondition(), nested(), tuple(), mixed(), swap(), unwinding(), updated());
console.log(spread(), typed(), [...gen()].join(), topOut);
awaited().then((o) => console.log(o));
