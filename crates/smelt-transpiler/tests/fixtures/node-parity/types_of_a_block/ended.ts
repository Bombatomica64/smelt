export {};
interface Item { n: number }
class Shape { side = 1; area(): number { return this.side; } }
function leaks(): string {
  for (let i = 0; i < 1; i++) { interface Item { z: number[] } const a: Item = { z: [i] }; console.log(a.z.length); }
  const x: Item = { n: 5 };
  { type Item = string; const s: Item = "s"; console.log(s); }
  const y: Item = { n: 6 };
  switch (x.n) { case 5: { interface Item { q: boolean } const z: Item = { q: true }; console.log(z.q); break; } default: console.log("no"); }
  const w: Item = { n: 7 };
  switch (x.n) { case 5: interface Item { r: string } const z: Item = { r: "r" }; console.log(z.r); case 6: console.log("six"); }
  const v: Item = { n: 8 };
  try { interface Item { t: number } const c: Item = { t: 1 }; console.log(c.t); } catch (e) { console.log(e); } finally { interface Item { u: number } const c: Item = { u: 2 }; console.log(c.u); }
  const u: Item = { n: 9 };
  return [x, y, w, v, u].map((o) => o.n).join();
}
console.log(leaks());
let held: { area(): number };
{
  class Shape { w = 4; area(): number { return this.w * 2; } }
  held = new Shape();
  const direct = new Shape();
  console.log(direct.w, direct.area());
}
console.log(held.area(), new Shape().area(), new Shape().side);
let late: any;
if (held.area() > 0) { class Shape { tag = "in"; who(): string { return this.tag; } } late = new Shape(); }
console.log(late.who(), new Shape().area());
