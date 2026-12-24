// A bound function (`f.bind(self, ..)`): its `length` is the target's less the bound arguments, its
// `name` is `bound ` and the target's.
function decl(a: number, b = 2): number { return a + b; }
class Calc { base = 10; add(a: number, b = 1): number { return this.base + a + b; } }
const calc = new Calc();
const dflt = (a: number, b: number, c = 1) => a + b + c;
type Three = (a: number, b: number, c: number) => number;
function bound(f: Three): number { return f.bind(null, 1).length; }
console.log(decl.bind(null, 1).length, calc.add.bind(calc).length, dflt.bind(null, 1).length, bound(dflt), bound((a) => a), decl.bind(null).length);
// An erased function binds at run time.
function addThree(a: number, b: number, c = 1): number { return a + b + c; }
const e: any = addThree;
const g = e.bind(null, 1);
console.log(e.length, e.name, g.length, g.name, g(2), g(2, 3));
const h = g.bind(null, 2, 3, 4);
console.log(h.length, h.name, h());
const m = Math.max.bind(null, 3);
console.log(m.length, m.name, m(9));
const u: any = e.bind();
console.log(u.length, u.name);
// A name read through an adapter to another signature.
class Hold { f: (a: number, b: number) => number; constructor(f: (a: number, b: number) => number) { this.f = f; } name(): string { const g = this.f; return g.name; } }
console.log(new Hold(decl).name(), new Hold(decl).f.name);
