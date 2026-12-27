function o(s?: Set<string>): string {
  let r = "";
  for (const x of s ?? []) r += x;
  return r;
}
console.log(o(new Set(["p", "q"])), o());
function any1(v: Set<string> | unknown[]): string { let r = ""; for (const x of v) r += String(x); return r + [...v].length; }
function any2(v: Map<string, number> | unknown[]): number { let n = 0; for (const _ of v) n++; return n + Array.from(v).length; }
function both<T>(v: Set<number> | T[]): string { const out: string[] = []; for (const x of v) out.push(`${x}`); return out.join("+"); }
function wide(v: Set<string> | number[] | string): string { const out: string[] = []; for (const x of v) out.push(typeof x + x); return out.join(); }
function m(e?: Map<string, number>): string { let r = ""; for (const [k, v] of e ?? []) r += k + v; const l = e ?? []; for (const [k] of l) r += k; return r; }
function c<T extends number[] | Set<number>>(v: T): number { let n = 0; for (const x of v) n += x; return n; }
console.log(any1(new Set(["a", "b"])), any1([1, "z"]), any2(new Map([["k", 1]])), any2([1, 2]));
console.log(both(new Set([1, 2])), both(["x"]), wide(new Set(["s"])), wide([4]), wide("hé"));
console.log(m(new Map([["k", 1], ["l", 2]])), m() === "", c([1, 2]), c(new Set([3])));
const live = new Set<string>(["q"]); let seen = 0; const lv: Set<string> | unknown[] = live as Set<string> | unknown[]; for (const x of lv) { seen++; if (seen < 3) live.add("n" + seen); } console.log(seen);
