// Absent arms, wider unions, bigint, a generic record and a plain narrowed read.
interface Maybe { v?: number | string; w: number | string | null; b: boolean | number }
function maybe(o: Maybe): void { if (typeof o.v === "number") { o.v += 1; o.v++; } if (typeof o.w === "number") { o.w += 1; o.w--; } if (typeof o.b === "number") { o.b += 1; } }
const m: Maybe = { v: 3, w: 4, b: 5 }; maybe(m); console.log(m.v, m.w, m.b);
const e: Maybe = { w: null, b: true }; maybe(e); console.log(e.v, e.w, e.b);
interface Opt { n?: number; z: number | null }
function opt(o: Opt): void { if (o.n !== undefined) { o.n += 1; o.n++; } if (o.z !== null) { o.z += 1; o.z *= 2; } if (o.n) { o.n -= 1; } }
const p: Opt = { n: 1, z: 1 }; opt(p); console.log(p.n, p.z); const q: Opt = { z: null }; opt(q); console.log(q.n, q.z);
interface Big { v: bigint | string }
function big(o: Big): void { if (typeof o.v === "bigint") { o.v += 1n; o.v *= 2n; o.v++; } }
const g: Big = { v: 3n }; big(g); console.log(g.v);
interface Box<T> { v: T | string }
function boxed(o: Box<number>): void { if (typeof o.v === "number") { o.v += 1; o.v++; } }
const b: Box<number> = { v: 3 }; boxed(b); console.log(b.v);
// Plain reads under an operator.
function reads(o: { v: number | string }, xs: (number | string)[], d: Record<string, number | string>, k: string): string {
  const out: (number | string)[] = [];
  if (typeof o.v === "number") out.push(o.v + 1, -o.v, o.v < 10 ? 1 : 0);
  if (typeof o["v"] === "number") out.push(o["v"] + 1);
  if (typeof xs[0] === "number") out.push(xs[0] + 1);
  if (typeof d.k === "number") out.push(d.k + 1);
  if (typeof d[k] === "number") out.push(d[k] + 1);
  return out.join();
}
console.log(reads({ v: 3 }, [4], { k: 5 }, "k"));
