// Untyped containers stored in a class instance, then changed by typed code.
class R { xs: number[] = []; rows: number[][] = []; by: Record<string, number[]> = {}; m: Map<string, number[]> = new Map(); s: Set<number> = new Set();
  add(n: number): void { this.xs.push(n); for (const r of this.rows) r.push(n); for (const k in this.by) this.by[k]!.push(n); for (const v of this.m.values()) v.push(n); this.s.add(n); } }
const r: any = new R(); const arr: any = [1]; const row: any = [2]; const list: any = [3]; const mv: any = [4]; const s: any = new Set([9]);
r.xs = arr; r.rows.push(row); r.by.k = list; r.m.set("k", mv); r.s = s; r.add(7);
console.log(arr.length, r.xs.length, row.length, r.rows[0].length, list.length, r.by.k.length, mv.length, r.m.get("k").length, s.size, r.s.has(7));
arr.push(8); row.push(8); console.log(r.xs.join(), r.rows[0].join(), r.xs === arr, r.rows[0] === row); r.xs = [5, 6]; arr.push(1); r.add(0); console.log(r.xs.join(), arr.join());
r.rows = [[1], [2]]; r.add(3); console.log(JSON.stringify(r.rows)); r.by = { a: [1] }; r.add(4); console.log(JSON.stringify(r.by));
type Hook = (n: number) => number;
interface Rec { cbs: Hook[]; ns: number[]; n: number }
const typed: Rec = { cbs: [(n) => n], ns: [1], n: 0 }; const rec: unknown = typed; const v = rec as { n: number; cbs: Hook[]; ns: number[] };
typed.n = 4; console.log(v.n, v.cbs.length, v.ns.length); typed.cbs.push((n) => n); typed.ns.push(2); console.log(v.cbs.length, v.ns.length);
