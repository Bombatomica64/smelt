// An untyped Map or Set that changes while a loop walks it: added members are
// visited, members deleted before they are reached are not.
const s: any = new Set([1, 2]);
for (const x of s) { if (x < 5) s.add(x + 2); console.log("s", x); }
const d: any = new Set(["a", "b", "c"]);
for (const x of d) { d.delete("b"); console.log("d", x); }
const m: any = new Map<string, number>([["a", 1], ["b", 2]]);
for (const [k, v] of m) { if (v < 4) m.set(k + k, v + 2); console.log(k, v); }
const dm: any = new Map<number, string>([[1, "a"], [2, "b"], [3, "c"]]);
for (const e of dm) { dm.delete(2); console.log(e[0], e[1]); }
const r: any = new Set([1, 2, 3]);
for (const x of r) { if (x === 1) { r.delete(1); r.add(1); r.delete(9); } console.log("r", x); if (r.size > 3) break; if (x === 3) r.clear(); }
const o: any = new Set([{ n: 1 }]);
for (const x of o) { if (x.n < 3) o.add({ n: x.n + 1 }); console.log("o", x.n); }
function walk(v: any): number { let n = 0; for (const x of v) n += x; return n; }
console.log(walk(new Set([1, 2, 3])), walk([4, 5]));
const f: any = new Set([1, 2]);
f.forEach((x: any) => { if (x < 4) f.add(x + 2); console.log("f", x); });
const vs: any = new Map<string, number>([["a", 1]]);
const it = vs.values(); vs.set("b", 2); console.log([...it].join());
const typed = new Set([1, 2]); const seen: any = typed;
for (const x of seen) { typed.add(7); if (x === 1) typed.delete(2); console.log("t", x); }
const raw: any = JSON.parse("[1,2]"); for (const x of raw) { if (x < 3) raw.push(x + 2); console.log("raw", x); }
