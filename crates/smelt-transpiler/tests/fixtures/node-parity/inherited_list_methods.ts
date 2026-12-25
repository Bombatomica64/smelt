// Array methods over a list a base class keeps, called from methods of its subclasses.
class Stack<T> { protected items: T[] = []; protected by: Record<string, T> = {}; push(x: T): this { this.items.push(x); this.by[String(x)] = x; return this; } }
class Words extends Stack<string> {
  a(): string { return this.items.reduce((a, b) => a + b, ""); }
  b(): string { return this.items.reduceRight((a, b) => a + b); }
  c(): string[] { return this.items.map((x) => x + "!"); }
  d(): string[] { return this.items.filter((x) => x > "a"); }
  e(): string | undefined { return this.items.find((x) => x > "a"); }
  f(): boolean { return this.items.some((x) => x === "b") && this.items.every((x) => x !== ""); }
  g(): string { return this.items.join("-"); }
  h(): string[] { return this.items.slice().sort((x, y) => (x < y ? 1 : -1)); }
  i(): number { return this.items.findIndex((x) => x === "b") + this.items.indexOf("b"); }
  j(): string[] { return this.items.flatMap((x) => [x, x]); }
  k(): string { let s = ""; this.items.forEach((x) => { s += x; }); return s; }
  l(): string { return Object.keys(this.by).reduce((x, y) => x + y); }
}
class Nums extends Stack<number> { sum(): number { return this.items.reduce((a, b) => a + b); } max(): number { return this.items.reduce((a, b) => (a > b ? a : b)); } }
const w = new Words().push("a").push("b"); console.log(w.a(), w.b(), w.c(), w.d(), w.e(), w.f(), w.g(), w.h(), w.i(), w.j(), w.k(), w.l());
const n = new Nums().push(3).push(4); console.log(n.sum(), n.max());
