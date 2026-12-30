// A variable that is given a value made from a reference to it.
type Item = { n: number; s: string; xs: number[]; o?: string };
function show(i: Item): string { return i.s + i.n + i.xs.join() + (i.o ?? "-") + ";"; }
function a(): string {
  let v: Item = { n: 1, s: "q", xs: [3] };
  v = { ...v, n: v.n + 1 };
  return show(v);
}
function loop(k: number): string {
  let v: Item = { n: 1, s: "q", xs: [3] };
  const first = v;
  for (let i = 0; i < k; i++) v = { ...v, s: v.s + i, o: "o" + i };
  return show(v) + show(first);
}
function through(k: number): string {
  let v: Item = { n: 1, s: "q", xs: [3] };
  const again = v;
  const third = again;
  v = { n: third.n + k, s: third.s + again.s, xs: third.xs };
  return show(v);
}
function field(k: number): string {
  const v: Item = { n: 1, s: "q", xs: [3] };
  const again = v;
  v.s = again.s + again.n;
  v.xs = again.xs.concat([k]);
  v.o = again.s;
  return show(v);
}
class Node2 { next?: Node2; name: string; constructor(name: string, next?: Node2) { this.name = name; this.next = next; } }
function walk(): string {
  let at: Node2 | undefined = new Node2("a", new Node2("b"));
  let out = "";
  while (at) { const now: Node2 = at; out += now.name; at = now.next; }
  return out;
}
function swap(): string {
  let p: Item = { n: 1, s: "p", xs: [1] };
  let q: Item = { n: 2, s: "q", xs: [2], o: "w" };
  for (let i = 0; i < 3; i++) { const t = p; p = { ...q, n: t.n }; q = { ...t, s: p.s + t.s }; }
  return show(p) + show(q);
}
console.log(a(), loop(3), through(2), field(4), walk(), swap());
function remake(s: string, xs: number[], n: number): Item { return { n: n + s.length + s.length, s: s + "!", xs: [...xs, n], o: s }; }
function calls(k: number): string {
  let v: Item = { n: 1, s: "q", xs: [3] };
  const again = v;
  v = remake(again.s, again.xs, k);
  const more = v;
  v = remake(more.s, more.xs, more.n);
  return show(v);
}
function called(k: number): string {
  let v: Item = { n: 1, s: "q", xs: [3] };
  const make = (s: string, xs: number[]): Item => ({ n: s.length, s, xs });
  for (let i = 0; i < k; i++) { const old = v; v = make(old.s + i, old.xs); }
  return show(v);
}
function inField(k: number): string {
  const box = { it: { n: 1, s: "q", xs: [3] } as Item, k };
  const it = box.it;
  box.it = remake(it.s, it.xs, k);
  const two = box.it;
  box.it = { ...two, n: two.n + 1 };
  return show(box.it);
}
function list(): string {
  let xs = ["b", "a"];
  const ys = xs;
  xs = ys.map((y) => y + ys.length);
  const zs = xs;
  xs = [...zs, zs[0]];
  let m: Record<string, string> = { a: "x" };
  const w = m;
  m = { ...w, b: w["a"] + "y" };
  return xs.join() + JSON.stringify(m);
}
console.log(calls(2), called(3), inField(5), list());
function lent(s: string, xs: number[]): Item { return { n: s.length + s.length + xs.length, s: "l", xs: [xs.length] }; }
function risky(s: string, xs: number[]): Item { if (s.length > 9) throw new Error(s); return { n: s.length + xs.length, s: "r", xs: [xs.length] }; }
function callsLent(): string {
  let v: Item = { n: 1, s: "q", xs: [3] };
  const again = v;
  v = lent(again.s, again.xs);
  const more = v;
  try { v = risky(more.s, more.xs); } catch (e) { return "no"; }
  for (let i = 0; i < 2; i++) { const old = v; v = lent(old.s, old.xs); v = risky(v.s, old.xs); }
  return show(v);
}
class Slot { it: Item; constructor() { this.it = { n: 1, s: "q", xs: [3] }; }
  turn(): void { const it = this.it; this.it = lent(it.s, it.xs); const b = this.it; this.it = { ...b, n: b.n + 1 }; } }
const slot = new Slot(); slot.turn();
async function later(): Promise<string> {
  let v: Item = { n: 1, s: "q", xs: [3] };
  const old = v;
  v = await Promise.resolve({ ...old, n: old.n + 1 });
  return show(v);
}
function maybe(k: number): string {
  let v: Item | undefined = { n: 1, s: "q", xs: [3] };
  const old = v;
  v = k > 1 ? { ...old, n: k } : undefined;
  let w: Item = old;
  const x = w;
  w = x.o === undefined ? { ...x, o: x.s } : x;
  return (v ? show(v) : "none") + show(w);
}
console.log(callsLent(), show(slot.it), maybe(1), maybe(2)); later().then((t) => console.log(t));
