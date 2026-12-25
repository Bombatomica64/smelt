// An array read from an erased object at an element type is the same array: a write reaches both.
interface Row { n: number }
interface Holder { xs: number[]; names?: string[] }
class Point { constructor(public x: number, public y: number) {} sum(): number { return this.x + this.y; } }

const show = (...values: unknown[]): void => console.log(JSON.stringify(values));

// The field was written after the read: the list is still the first array.
function kept(o: any) { const l: number[] = o.xs; o.xs = [0]; l.push(5); show(o, l); }
kept({ xs: [1] });

// Two reads are one array.
function parsed(text: string) {
  const o = JSON.parse(text);
  const a: number[] = o.xs;
  a.push(1);
  const b = o.xs as number[];
  b.push(2);
  show(o, a, b, a === b, a === o.xs, o.xs.length);
}
parsed('{"xs":[5]}');

// Every write, from the typed side and from the erased one.
function writes(o: any) {
  const l: number[] = o.xs;
  l.push(9, 8); show(o.xs, l);
  l.pop(); show(o.xs, l);
  l.shift(); show(o.xs, l);
  l.unshift(70, 71); show(o.xs, l);
  l.splice(1, 1, 5, 6); show(o.xs, l);
  l[0] = 42; show(o.xs, l);
  l.sort((p, q) => p - q); show(o.xs, l);
  l.reverse(); show(o.xs, l);
  l.length = 2; show(o.xs, l);
  o.xs.push(100); show(o.xs, l);
  o.xs[0] = -1; show(o.xs, l);
  o.xs.splice(1, 1); show(o.xs, l);
  o.xs.sort(); show(o.xs, l);
  o.xs.reverse(); show(o.xs, l);
  o.xs.pop(); show(o.xs, l);
  o.xs.length = 0; show(o.xs, l);
  l.push(3); o.xs.push(4); l.push(5); show(o.xs, l);
}
writes({ xs: [3, 1, 2] });

// Whatever the array came from: an element, a Map value, an argument, a captured value.
function sources(o: any, m: Map<string, any>, list: any[]) {
  const first: number[] = o[0]; first.push(1);
  const held: number[] = m.get("a"); held.push(2);
  const item: string[] = list[0]; item.push("z");
  const add = (xs: number[]) => { xs.push(7); };
  add(o[1]);
  const later = () => { const c: number[] = o[1]; c.push(8); };
  later();
  show(o, m.get("a"), list);
}
sources([[0], [0]], new Map<string, any>([["a", [1]]]), [["y"]]);

// Element types: objects, classes, nested lists, tuples, optionals, unions, booleans, functions.
function rows(o: any) {
  const r: { n: number }[] = o.rows; r.push({ n: 2 }); show(o, r);
  const named: Row[] = o.rows; named.push({ n: 3 }); show(o, r, named);
  named.sort((p, q) => q.n - p.n); show(o, r, named);
  named[0].n = 30; show(o, named);
}
rows({ rows: [{ n: 1 }] });
function points(o: any) {
  const p: Point[] = o.ps; const first = p[0];
  p.push(new Point(3, 4)); show(o.ps.length, o.ps[1].x, p[1].sum(), first === o.ps[0]);
  p.reverse(); show(o.ps[1] === first, p[1] === first, o.ps[0].sum());
}
points({ ps: [new Point(1, 2)] });
function nested(o: any) {
  const g: number[][] = o.g; g[0].push(1); g.push([5]); g[1].push(6); show(o, g);
  o.g[0].push(2); o.g.push([7]); show(o, g); g[2].push(8); show(o, g);
  const inner: number[] = o.g[0]; inner.push(3); show(o, g, inner);
}
nested({ g: [[0]] });
function others(o: any) {
  const pairs: [string, number][] = o.pairs; pairs.push(["b", 2]); show(o.pairs, pairs);
  const flags: boolean[] = o.flags; flags.push(false); show(o.flags, flags);
  const maybe: (number | null)[] = o.maybe; maybe.push(null, 4); show(o.maybe, maybe);
  const mixed: (number | string)[] = o.mixed; mixed.push("s", 5); show(o.mixed, mixed);
  const calls: (() => number)[] = o.calls; calls.push(() => 2); console.log(o.calls.length, o.calls[1](), calls[0]());
}
others({ pairs: [["a", 1]], flags: [true], maybe: [1], mixed: [1, "a"], calls: [() => 1] });

// Inside a typed object, and handed to a callback typed code declares.
function holder(o: any) {
  const h = o as Holder; h.xs.push(4); o.xs.push(5); show(o, h.xs);
  const { xs, names } = o as Holder; xs.push(6); names?.push("n"); show(o, xs);
}
holder({ xs: [1], names: ["a"] });
function called(o: any, each: any) { each(o.xs); show(o); }
called({ xs: [1] }, (xs: number[]) => { xs.push(2); });
function filled(xs: unknown[]) { const l = xs as number[]; l.push(1); xs.push(2); show(xs, l); }
filled([0]);
function kinds(o: any) { const l = o.xs as string[]; l.push("c"); o.xs.push("d"); show(o, l.join("-"), l.length, [...l], l.map((s) => s + "!")); for (const s of l) show(s); }
kinds({ xs: ["a", "b"] });
// Elements, records and nested arrays at once, from a literal and from parsed text.
function views(o: any): string {
  const list: number[] = o.xs;
  list.push(1);
  const texts: string[] = o.ts;
  texts.push("b");
  const rows: { n: number }[] = o.rows;
  rows.push({ n: 2 });
  const nested: number[][] = o.nested;
  nested.push([3]); nested[0]!.push(4);
  o.xs.push(6);
  return JSON.stringify([o, list, texts, rows, nested]);
}
console.log(views({ xs: [0], ts: ["a"], rows: [{ n: 1 }], nested: [[1]] }));
console.log(views(JSON.parse('{"xs":[0],"ts":["a"],"rows":[{"n":1}],"nested":[[1]]}')));
