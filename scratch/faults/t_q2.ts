class P { n = 1; xs: number[] = []; }
interface R { n: number; in: { k: number } }
function f(): string {
  const o = new P();
  const r: R = { n: 1, in: { k: 1 } };
  const d: Record<string, number> = { a: 1 };
  const l = [1, 2];
  class A { static size = 1; }
  class B { static z = 0; m(): string { return `${o.n} ${r.n} ${r.in.k} ${d["a"]} ${l[0]} ${A.size} ${o.xs.length}`; } }
  const b = new B();
  o.n = 2; r.n = 3; r.in.k = 4; d["a"] = 5; l[0] = 6; A.size = 7; o.xs = [1];
  const s = b.m();
  A.size += 1; o.n++; r.in.k *= 2; l[0] = l[0]! + 1; d["a"] = d["a"]! - 1;
  return s + " | " + b.m();
}
console.log(f());
