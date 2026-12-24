// A named record, or a class instance, where the object type is written in place.
export {};
interface Loose { column: number }
interface Pair { a: Loose; b?: { column: number } }
class Meter { column = 3; size(): number { return this.column; } }
const wide: Loose = { column: 0.5 };
function f(w: { column: number } | undefined) { return w?.column; }
function g(w: { column: number }) { w.column += 1; return w.column; }
function h(w?: { column: number; extra?: string } | null) { return (w?.column ?? -1) + (w?.extra ?? "none"); }
function j(p: { a: { column: number } }) { p.a.column = 7; return p.a; }
function k<T extends { column: number }>(t: T): T { t.column *= 2; return t; }
console.log(f(wide), f(undefined), f({ column: 4 }));
console.log(g(wide), wide.column, h(wide), h(), h(null), h({ column: 1, extra: "e" }));
const p: Pair = { a: wide }; console.log(j(p) === wide, wide.column);
p.b = wide; console.log(f(p.b), p.b === wide, k(wide) === wide, wide.column);
const m = new Meter(); console.log(f(m), g(m), m.size());
const cb = (w: { column: number } | null): number => (w ? w.column : 0); console.log(cb(wide), cb(null), [wide, m].map(cb).join());
