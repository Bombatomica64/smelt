/** A record and an instance seen through a second interface after a value without a type. */
interface A { v: number; w: number } interface B { v: number }
class C { constructor(public v: number, public w: number) {} }
const x: A = { v: 1, w: 2 }; const direct: B = x; direct.v = 3; console.log(x.v);
const z: any = x; const y: B = z; y.v = 5; console.log(x.v, y === direct);
const list: any[] = [x]; for (const b of list as B[]) b.v = 6; console.log(x.v);
const c = new C(1, 2); const cb: B = c; cb.v = 7; const cz: any = c; const cy: B = cz; cy.v = 8; console.log(c.v, cy === cb); const cu: unknown = c; (cu as B).v = 9; console.log(c.v);
x.v = 1;
c.v = 2;
function f(b: B) { b.v++; return b.v; } const u: unknown = x; const w: unknown = c; console.log(f(u as B), x.v, f(w as B), c.v); const items: unknown[] = [x, c]; for (const i of items) f(i as B); console.log(x.v, c.v);
const m = new Map<string, any>([["x", x]]); f(m.get("x")); console.log(x.v); const o: Record<string, unknown> = { c }; f(o["c"] as B); console.log(c.v);
export {};
