// Objects that may own more than their type declares, or hold it otherwise: the object is asked.
type Pair = { x: number; y: number };
function direct(p: Pair): string { return Object.values(p).join(); }
function entries(p: Pair): string { return Object.entries(p).map(([key, n]) => key + "=" + n).join(); }
const big = { x: 1, y: 2, z: "s" };
console.log(direct(big), entries(big), Object.keys(big as Pair));
direct({ x: 0, y: 0 });

// Never wider, in the same program.
type Own = { x: number; w: number };
const own: Own = { x: 5, w: 6 };
console.log(Object.values(own).map((n) => n.toFixed(1)), Object.entries(own));

type Size = { width: number; height: number };
class Rect { width = 3; height = 4; name = "rect"; area(): number { return this.width * this.height; } }
function size(s: Size): string { return Object.entries(s).map(([k, v]) => `${k}:${v}`).join(); }
console.log(size(new Rect()));

type Maybe = { a: number; b?: string };
const more = { a: 1, b: "b", c: true }; const maybe: Maybe = more;
console.log(Object.values(maybe), Object.keys(maybe));

type Grown = { g: number };
function grow(value: any): void { value.extra = "grown"; }
const grown: Grown = { g: 1 }; grow(grown);
console.log(Object.values(grown), Object.keys(grown));

type Parsed = { p: number };
const parsed = JSON.parse('{"p":1,"q":"extra","7":null}') as Parsed;
console.log(Object.values(parsed), Object.entries(parsed));

type Retyped = { r: number; s: number };
const retyped: Retyped = { r: 1, s: 2 }; (retyped as any).r = "text";
console.log(Object.values(retyped));
type Loose = { v: number | string }; type Tight = { v: number };
function loosen(o: Loose): void { o.v = "loose"; }
const tight: Tight = { v: 1 }; loosen(tight); console.log(Object.values(tight));

type Ab = { a: number; b: number }; type Ba = { b: number; a: number };
const ba: Ba = { b: 2, a: 1 }; const ab: Ab = ba;
console.log(Object.keys(ab), Object.values(ab));

class Config { static version = 3; static host = "h"; }
const config: { version: number } = Config;
console.log(Object.keys(config), Object.values(config));

type Kept = { k: number; l: number };
const wide = { k: 3, l: 1, m: "m" };
function values(k: Kept): unknown[] { return Object.values(k); }
class Store { held: unknown[] = []; }
const store = new Store(); store.held = values(wide);
console.log(store.held, values(wide).sort(), values({ k: 9, l: 8 }));
type Made = { t: number };
const source: unknown = { t: 1, u: 2 }; const fromUnknown = source as Made;
console.log(Object.values(fromUnknown));
