interface Item { n: number; s: string; xs: number[]; o?: number }
class Box { v: Item; constructor(v: Item) { this.v = v; } bump(): number { this.v.n += 10; return this.v.n; } }
function g(): void {
  const v: Item = { n: 1, s: "a", xs: [1] };
  const w: Item = v;
  const f = (a: number): number => { v.n = v.n + a; v.o = a; return v.n * 2; };
  const t = (): string => { w.s = w.s + "x"; return v.s + "!"; };
  const l = (): number[] => { v.xs.push(9); return w.xs; };
  w.n = f(w.n);
  console.log(v.n, w.o);
  v.n = f(f(w.n));
  console.log(w.n);
  w.o = f(v.o ?? 3);
  console.log(v.o, v.n);
  v.s = t() + w.s;
  console.log(w.s);
  w.xs = l();
  console.log(v.xs.length, w.xs[1]);
  w.n += f(1);
  console.log(v.n);
  const b = new Box(v);
  w.n = b.bump() + v.n;
  b.v.n = b.bump() - w.n;
  console.log(v.n, b.v === w);
  const m: Record<string, Item> = { k: v };
  m["k"].n = f(m["k"].n);
  console.log(w.n);
}
g();
