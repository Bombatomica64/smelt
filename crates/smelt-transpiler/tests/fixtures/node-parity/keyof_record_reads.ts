interface Shape { kind: "a" | "b"; size: number; run?: (n: number) => number }
interface Plain { kind: string; size: number }
function outer(): void {
  const s: Shape = { kind: "a", size: 1 };
  const p: Plain = { kind: "z", size: 3 };
  function pick<K extends keyof Shape>(name: K): Shape[K] { return s[name]; }
  function plain<K extends keyof Plain>(name: K): Plain[K] { return p[name]; }
  function any(name: "size" | "kind"): string | number { return p[name]; }
  console.log(pick("size"), pick("kind"));
  console.log(plain("size"), plain("kind"));
  console.log(any("size"), any("kind"));
}
outer();
const g: Plain = { kind: "z", size: 3 };
function top<K extends keyof Plain>(o: Plain, name: K): Plain[K] { return o[name]; }
console.log(top(g, "size"), top(g, "kind"));
interface Tagged { kind: "a" | "b"; size: number; run?: (n: number) => number; note?: string; tag: string | number; gone: string | null }
const shape: Tagged = { kind: "a", size: 3, tag: 4, gone: null };
function topTagged<K extends keyof Tagged>(o: Tagged, name: K): Tagged[K] { return o[name]; }
function wide(o: Tagged, name: keyof Tagged): unknown { return o[name]; }
console.log(topTagged(shape, "size") + 1, topTagged(shape, "kind"), topTagged(shape, "note"), topTagged(shape, "tag"), topTagged(shape, "gone"), topTagged(shape, "run") === undefined);
console.log(wide(shape, "size"), wide(shape, "note"), wide(shape, "gone"));
class Box { size = 1; label = "x"; grow(): number { this.size++; return this.size; } get twice(): number { return this.size * 2; } }
function prop<K extends keyof Box>(b: Box, name: K): Box[K] { return b[name]; }
const b = new Box();
console.log(prop(b, "size"), prop(b, "label"), prop(b, "twice"));
const set = <K extends keyof Tagged>(o: Tagged, name: K, value: Tagged[K]): void => { o[name] = value; };
set(shape, "size", 8); set(shape, "note", "n");
console.log(shape.size, shape.note);
const get = <T, K extends keyof T>(o: T, name: K): T[K] => o[name];
console.log(get(shape, "size"), get(shape, "note"), get({ a: 1 }, "a"));
