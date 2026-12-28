// A union with a type parameter in a record at a number and at a function, by itself and in each container.
interface Named<T> { d: Record<string, T | string>; name: string }
function named<T>(name: string, k: string, v: T): Named<T> { const n: Named<T> = { name, d: {} }; n.d[k] = v; return n; }
const n = named<number>("n", "q", 1); n.d.r = 2; console.log(n.name.length, n.d.q, n.d["r"], Object.values(n.d).join());
const f = named<() => number>("f", "run", () => 3); const run = f.d["run"]; console.log(typeof run === "function" ? run() : run);
interface Many<T> { l: (T | string)[]; o: Map<string, T | string>; h: T | string; d: Record<string, T | string> }
const m: Many<number> = { l: [1, "a"], o: new Map(), h: 1, d: {} }; m.l.push(3); m.o.set("k", 5); console.log(m.l[0], m.l.length, m.o.get("k"));
const ml = m.l; ml.push(4); console.log(m.l.length, m.l === ml);
const one = (): number => 1;
const s: Many<() => number> = { l: ["z"], o: new Map(), h: one, d: {} };
s.l.push(() => 4); s.o.set("k", () => 5);
const g = s.l[1], h = s.o.get("k");
console.log(s.l.length, typeof g === "function" ? g() : g, typeof h === "function" ? h() : h, s.h === one);
const l = s.l; l.push(one); console.log(s.l.length, l === s.l);
const o = s.o; o.set("x", "t"); console.log(s.o.size, typeof s.o.get("x"), o === s.o);
const d = s.d; d.x = one; d.y = "t"; const dx = s.d["x"]; console.log(Object.keys(s.d).length, typeof dx === "function" ? dx() : dx);
l.push("u"); s.h = "w"; s.l.push(s.h); console.log(s.l.map((v) => typeof v).join(), typeof s.h);
