// An optional method that writes the object it is called on.
export {};
interface R { n: number; bump?: () => void; add?: (by: number) => number; }
const r: R = { n: 1 };
r.bump = () => { r.n += 1; };
r.bump?.();
console.log(r.n);
function make(): R { const own: R = { n: 5, add: (by) => { own.n += by; return own.n; } }; return own; }
const m = make();
console.log(m.add?.(2), m.n, m.bump?.());
class C { n = 0; hook?: (by: number) => void; run(): number { this.hook?.(3); return this.n; } }
const c = new C();
c.hook = (by) => { c.n += by; };
console.log(c.run(), c.run());
