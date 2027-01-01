// What the default of a parameter reads is typed as TypeScript types it: a variable of the
// function around, also where the default has names of its own.
// plain locals: the closure in the default has a parameter where the outer body has `n`
function direct(n: string, a: number): string {
  function pick(late = (x: number) => n) { return late(1); }
  const arrow = (late = (x: number) => n) => late(1);
  const written = function (late = (x: number) => n) { return late(1); };
  return [pick(), arrow(), written()].join("|");
}
console.log(direct("s", 2));
// a default that makes locals of its own before it reads `n`
function own(n: string, a: number, c: boolean): string {
  function pick(k = { ...(c && { a: 1 }), b: n }) { return JSON.stringify(k); }
  const arrow = (k = [a, 2].map((x) => x + 1).concat(1).length > 0 ? n : n) => k;
  const swap = (k = [1, 2].map((x) => n)) => k.join();
  function last(k = [1, 2].map((x) => n)) { return k.join(); }
  return [pick(), arrow(), swap(), last()].join("|");
}
console.log(own("s", 2, true), own("t", 3, false));
// parameter properties, constructors, and names of the module
const word = "w";
let count = 1;
function properties(n: string, a: number): string {
  class Local {
    constructor(public late = (x: number) => n, readonly list = [1, 2].map((x) => n)) {}
  }
  class Plain { got: string; constructor(late = (x: number) => n) { this.got = late(1); } }
  const one = new Local();
  function mod(late = (x: number) => word + count, k = count, w = word) { return late(1) + k.toFixed(1) + w; }
  const arrow = (late = (x: number) => word, k = count, sum = a + 1, text = n + a) => late(1) + k.toFixed(1) + sum.toFixed(1) + text;
  return [one.late(1), one.list.join(), new Plain().got, mod(), arrow()].join("|");
}
console.log(properties("s", 2), properties("u", 3));
{
  const inner = "i";
  const show = (late = (x: number) => inner, k = inner) => late(1) + k;
  console.log(show());
}
// `this`, earlier parameters, constructor functions, methods beside locals
function Point(this: any, n: string, a: number) { this.late = (x: number) => n; this.n = n; }
function nested(n: string, a: number): string {
  const p = new (Point as any)(n, a);
  class Local {
    name = "l" + n;
    pick(b: number, late = (x: number) => this.name, k = b, both = [b, a].map((x) => n + b)) { return late(1) + k.toFixed(1) + both.join("-"); }
    static s(late = (x: number) => n, k = n) { return late(1) + k; }
  }
  const o = { m(late = (x: number) => n, k = n) { return late(1) + k; } };
  const nested = (q: string) => { const inner = (late = (x: number) => q + n, k = q) => late(1) + k; return inner(); };
  function early(b: string, late = (x: number) => b, k = b) { return late(1) + k; }
  return [p.late(1), p.n, new Local().pick(3), Local.s(), o.m(), nested("q"), early("b")].join("|");
}
console.log(nested("s", 2), nested("u", 3));
// What the parameters of a function inside another function read.
function inner(n: string, a: number): string {
  const arrow = () => { const inner = (k = n, { z = a }: { z?: number } = {}) => `${k}${z}`; return inner() + inner("k", { z: 0 }); };
  const written = () => { const inner = function (k = n, [z = a]: number[] = []) { return `${k}${z}`; }; return inner(); };
  const declared = () => { function inner(k = n, { z = a }: { z?: number } = {}) { return `${k}${z}`; } return inner(); };
  const passed = () => ["x"].map((x) => { const inner = (k = n + a) => k + x; return inner(); }).join();
  const hidden = () => { const inner = ({ n }: { n: string }, [a]: number[], ...rest: string[]) => n + a + rest.length; return inner({ n: "own" }, [9]); };
  let count = 0;
  const twice = () => { const inner = (k = ++count) => k; return inner() + inner(); };
  return [arrow(), written(), declared(), passed(), hidden(), twice(), count].join("|");
}
console.log(inner("s", 2), inner("u", 3));
