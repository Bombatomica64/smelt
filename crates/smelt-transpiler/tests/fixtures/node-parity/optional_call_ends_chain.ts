// `?.` ends the whole chain: what follows an optional call runs only where the
// call did, for a typed value and for an erased one.
type S = (a: number) => string;
function opts(on: boolean): S | undefined { return on ? (a) => `v${a}` : undefined; }
const off = opts(false); const on = opts(true);
console.log(on?.(1).length, off?.(1).length);
interface H { m?: S }
const h: H = {}; 
console.log(h.m?.(1).length);
console.log(h.m?.(1).toUpperCase().length);
let runs = 0;
function tick(): number { runs += 1; return runs; }
interface Deep { name: string; next?: (n: number) => Deep; tags: string[]; leaf(n: number): Deep }
function deep(name: string, link: boolean): Deep {
  const d: Deep = { name, tags: [name, "t"], leaf: (n) => deep(`${name}.${n}`, false) };
  if (link) d.next = (n) => deep(`${name}/${n}`, n > 1);
  return d;
}
const d1 = deep("r", true); const d0 = deep("z", false);
console.log(d1.next?.(tick()).name, d0.next?.(tick()).name, runs);
console.log(d1.next?.(2).next?.(tick()).name, d1.next?.(1).next?.(tick()).name, d0.next?.(2).next?.(tick()).name, runs);
console.log(d1.next?.(2).tags[1], d0.next?.(2).tags[tick()], runs);
console.log(d1.next?.(2).leaf(tick()).name, d0.next?.(2).leaf(tick()).name, runs);
console.log(d1.next?.(1)!.tags.length, d0.next?.(1)!.tags.length);
const maybe: Deep | undefined = runs > 100 ? d1 : undefined;
function find(on: boolean): Deep | undefined { return on ? d1 : undefined; }
console.log(find(true)?.leaf(3).name, find(false)?.leaf(tick()).name.length, maybe?.leaf(tick()).tags.map((t) => t + "!"), runs);
if (d0.next?.(1).name === undefined) console.log("absent");
const words = (on: boolean): (() => string[]) | null => (on ? () => ["b", "a"] : null);
console.log(words(true)?.().sort().join("+"), words(false)?.().sort().join("+"));
class Node1 { constructor(public v: number) {} plus(n: number): Node1 { return new Node1(this.v + n); } }
const mk = (on: boolean): ((n: number) => Node1) | undefined => (on ? (n) => new Node1(n) : undefined);
console.log(mk(true)?.(1).plus(2).v, mk(false)?.(1).plus(tick()).v, runs);
function anyf(on: boolean): any { return on ? { f: (n: number) => ({ g: () => n + 1, h: n }) , c: 5 } : undefined; }
console.log(anyf(true)?.f(1).g(), anyf(false)?.f(1).h, anyf(true)?.f?.(1).h, anyf(false)?.f?.(1).h);
try { console.log(anyf(false)?.f(1).g()); } catch (e) { console.log("threw"); }
const rec: Record<string, any> = { x: 3, k: function (this: any) { return this.x; } };
console.log(rec["k"]?.(), rec["q"]?.(tick()), runs);
const table: Record<string, any> = { x: 3, k: function (this: any) { return this.x; } };
function show(f: () => unknown): void { try { console.log(f(), runs); } catch (e) { console.log("threw", runs); } }
show(() => table["k"]());
show(() => table["k"]?.());
show(() => table["q"]?.(tick()));
show(() => table.k?.());
function erased(on: boolean): any { return on ? { x: 9, f: (n: number) => ({ g: () => n + 1, h: n }), m: function (this: any) { return this; }, u: () => undefined } : undefined; }
show(() => erased(true)?.f(1).g());
show(() => erased(false)?.f(1).g());
show(() => erased(true)?.f?.(1).g());
show(() => erased(true).zz?.(tick()).g());
show(() => erased(true)?.m().x);
show(() => erased(true)?.m?.().x);
show(() => erased(true)["m"]?.().x);
show(() => erased(true)?.u().g());
show(() => erased(true).u?.().g());
