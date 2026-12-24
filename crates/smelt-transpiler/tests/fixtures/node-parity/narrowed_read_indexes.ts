// A narrowed read that finds an element: the index is a number, whatever takes
// the element. `k` is another object here, so nothing changed the index.
interface Wide { v: number | string }
interface Num { v: number }
interface Key { v: string }
function id(s: number | string): number | string { return s; }
function logged(xs: string[], o: Wide, k: Num): void { o.v = 1; k.v = 2; console.log(xs[o.v]); }
function returned(xs: (number | string)[], o: Wide, k: Num): number | string { o.v = 1; k.v = 2; return xs[o.v]; }
function called(xs: (number | string)[], o: Wide, k: Num): number | string { o.v = 1; k.v = 2; return id(xs[o.v]); }
function bound(xs: (number | string)[], o: Wide, k: Num): number | string { o.v = 1; k.v = 2; const s: number | string = xs[o.v]; return s; }
function stored(xs: (number | string)[], o: Wide, k: Num): Wide { const w: Wide = { v: 0 }; o.v = 1; k.v = 2; w.v = xs[o.v]; return w; }
function keyed(d: Record<string, number | string>, o: Wide, k: Key): number | string { o.v = "k"; k.v = "m"; console.log(d[o.v]); return d[o.v]; }
function put(xs: (number | string)[], o: Wide, k: Num): void { o.v = 1; k.v = 2; xs[o.v] = "new"; }
function text(xs: string[], o: Wide, k: Num): string { o.v = 1; k.v = 2; return `${xs[o.v]} ${o.v} ${String(xs[o.v])}`; }
function same(xs: string[], o: Wide, k: Num): boolean { o.v = 1; k.v = 2; return xs[o.v] === "bb"; }
const xs = ["a", "bb", "ccc"];
const mixed: (number | string)[] = [1, "two", 3];
const d: Record<string, number | string> = { k: 7, m: 8 };
const o = (): Wide => ({ v: 0 });
logged(xs, o(), { v: 0 });
console.log(returned(mixed, o(), { v: 0 }), called(mixed, o(), { v: 0 }), bound(mixed, o(), { v: 0 }), stored(mixed, o(), { v: 0 }).v);
console.log(keyed(d, o(), { v: "" }));
put(mixed, o(), { v: 0 }); console.log(mixed.join());
console.log(text(xs, o(), { v: 0 }), same(xs, o(), { v: 0 }));
