interface R { n: number; readonly size: number; tag?: string; list: number[] }
class C { n = 1; tag?: string; list = [1]; get size() { return this.n * 2; } }
interface S { size: number; n: number }
class D { n = 1; get size() { return this.n * 2; } set size(v: number) { this.n = v / 2; } }
const c = new C(); const r: R = c;
r.n = 5; console.log(c.n, r.n, r.size, c.size); c.n = 7; console.log(r.n, r.size);
r.n += 2; r.n++; console.log(c.n, r.n); r.tag = "x"; console.log(c.tag); r.list.push(2); r.list = [9]; console.log(c.list, r.list, r.tag?.length); delete r.tag; console.log(c.tag, "tag" in c);
const d = new D(); const s: S = d; s.size = 10; console.log(d.n, s.n, s.size, d.size); s.n = 1; console.log(d.size);
const o: S = { n: 1, get size() { return 5; } }; o.n = 3; console.log(o.n, o.size, o);
const { n, size } = r; console.log(n, size, { ...r }.n, r === c);
function f(x: S): void { x.n = 100; } f(d); console.log(d.n, d.size);
