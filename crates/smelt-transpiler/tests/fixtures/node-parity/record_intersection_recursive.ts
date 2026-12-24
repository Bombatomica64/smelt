interface Left { a: number }
type N = Left & { next: N | null };
const n: N = { a: 1, next: { a: 2, next: null } };
let sum = 0; for (let c: N | null = n; c; c = c.next) { const l: Left = c; l.a *= 10; sum += c.a; }
console.log(sum, JSON.stringify(n));
interface Rest { next: (Left & Rest) | null; v: number }
const r: Rest = { next: { a: 5, next: null, v: 2 }, v: 1 };
const inner = r.next; if (inner) { const l: Left = inner; l.a = 6; const rr: Rest = inner; rr.v = 3; }
console.log(JSON.stringify(r));
interface A { child: A | null; x: number } interface B { child: B | null; y: number }
type AB = A & B;
const ab: AB = { child: { child: null, x: 3, y: 4 }, x: 1, y: 2 };
const b: B = ab; b.y = 40;
console.log(ab.child?.x, ab.y, JSON.stringify(ab));
type M = Left & Rec; type Rec = { kids: M[] };
const m: M = { a: 1, kids: [{ a: 2, kids: [] }] };
function total(x: M): number { return x.a + x.kids.reduce((s, k) => s + total(k), 0); }
console.log(total(m));
type T = ({ k: "leaf" } | { k: "node"; l: T; r: T }) & { w: number };
function weigh(t: T): number { return t.k === "leaf" ? t.w : t.w + weigh(t.l) + weigh(t.r); }
console.log(weigh({ k: "node", w: 1, l: { k: "leaf", w: 2 }, r: { k: "leaf", w: 3 } }));
type G<T> = { item: T } & { rest: G<T> | null };
const g: G<string> = { item: "a", rest: { item: "b", rest: null } };
console.log(g.item + g.rest?.item);
