class Log { static lines: string[] = []; static add(s: string) { this.lines.push(s); return this.lines.length; } static #secret = 4; static peek() { return Log.#secret; } }
const seen: string[] = [];
for (const n of ["a", "b"]) {
  class Sub extends Log { static tag = n; static both() { return Sub.tag + this.add(n) + Log.lines.join(); } }
  seen.push(Sub.both(), String(Sub.peek()), String(new Sub() instanceof Log));
}
console.log(seen, Log.lines, Log.add("z"));
function boxes(n: number) {
  class Box { static made = 0; size = n; constructor() { Box.made++; } }
  function inner(m: number) { return class Big extends Box { more = m; }; }
  const Big = inner(1), Big2 = inner(2);
  const one = new Big(), two = new Big2();
  return [one.size, two.more, Box.made, one instanceof Box, one instanceof Big, one instanceof Big2].join();
}
console.log(boxes(3), boxes(4));
class Root { static made = 0; static get kind(): string { return "root " + this.made; } static set kind(v: string) { this.made = v.length; } }
class Shape extends Root { static unit = 1; }
function named() { return class Named extends Shape { }; }
const A = named();
function early() { return Shape.made + Shape.unit; }
console.log(early());
Root.kind = "1";
console.log(Root.made);
Shape.kind = "12345";
console.log(Root.made, Shape.made);
A.kind = "123";
console.log(Root.made, Shape.made, A.made);
class P { n = 0; set k(v: string) { this.n = v.length; } } class Q extends P {} const q = new Q(); q.k = "abc"; console.log(q.n);
function make(n: number) { return class Box { static size = n; v = n; twice() { return this.v * 2; } }; }
function f(k: number) { const B = make(k); return class C extends B { more() { return this.twice() + 1; } }; }
const X = f(1), Y = f(2);
console.log(new X().more(), new Y().more(), X.size, Y.size, new X() instanceof Y);
