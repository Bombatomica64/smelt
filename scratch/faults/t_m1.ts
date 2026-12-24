class S { m = new Map<string, number>(); l = "q"; n = 3; }
function f(s: S): void { s.m.set(s.l, s.n); s.m.delete(s.l); }
interface P { m: Map<string, number>; l: string }
function g(p: P): void { p.m.set(p.l, 1); p.m.set(p.l, p.m.size); }
const s = new S(); const t = s; f(s); s.n = 4; const p: P = { m: new Map(), l: "a" }; g(p); console.log(t.m.size, p.m.size);
