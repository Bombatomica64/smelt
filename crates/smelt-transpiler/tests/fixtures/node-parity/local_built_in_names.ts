import { mine, URL as Mine } from "./shapes.ts";

// A class declared in a function has a built-in's name there, and only there.
function local() {
  class Map { constructor(public n: number) {} size() { return "local " + this.n; } }
  class URL extends Map { path() { return "/" + this.n; } }
  const all: Map[] = [new Map(1), new URL(2)];
  return [all.map((m) => m.size()), new URL(3).path(), new URL(4) instanceof Map];
}
function other() {
  class Map { readonly kind = "another"; }
  return new Map().kind;
}
console.log(local(), other());

const url = new URL("https://a.b/c?d=1");
const counts = new Map([["a", 1]]);
counts.set("b", 2);
console.log(url.pathname, url instanceof URL, counts.size, counts.get("b"), counts instanceof Map, Map.name);
console.log(mine.show(), mine instanceof Mine, new Mine("x").show());

{
  enum Number { One = 1, Two }
  class Error { constructor(readonly message: string) {} }
  console.log(Number.Two, new Error("e").message);
}
console.log(Number("3") + 1, new Error("real").message, new Error("x") instanceof Error);
function thrown() {
  class TypeError { constructor(readonly why: string) {} }
  try { throw new TypeError("mine"); } catch (e) { return e instanceof TypeError ? e.why : "no"; }
}
try { (null as any).x; } catch (e) { console.log(e instanceof TypeError, thrown()); }
