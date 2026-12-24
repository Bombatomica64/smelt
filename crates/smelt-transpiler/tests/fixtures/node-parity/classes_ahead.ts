// Classes named before they are declared: what a conditional joins, and reads through the union.
let steps = "";
class Step { constructor(public name: string) {} get next(): Step | Stop | undefined { steps += this.name; return this.name === "a" ? new Step("b") : this.name === "b" ? new Stop() : undefined; } }
class Stop { name = "stop"; next: Step | Stop | undefined = undefined; }
type Path = Step | Stop | undefined;
function direct(x: Step | Stop): string { return `${x.next?.name}`; }
function local(x: Step | Stop): string { const y = x.next; return `${y?.name}`; }
function one(x: Path): string { return `${x?.next?.name}`; }
function two(x: Path): string { return `${x?.next?.next?.name}`; }
function three(x: Path): string { return `${x?.next?.next?.next?.name}`; }
function all(x: Path): string { return `${x?.next?.name} ${x?.next?.next?.name} ${x?.next?.next?.next?.name}`; }
function halfway(x: Path): string { const y = x?.next; const z = y?.next; return `${y?.name} ${z?.name} ${z?.next?.name}`; }
function walked(x: Path): string { let text = ""; let at: Path = x; while (at !== undefined) { text += at.name; at = at.next; } return text; }
function starts(): Path[] { const held = new Stop(); held.next = new Step("a"); return [new Step("a"), new Step("b"), new Step("c"), new Stop(), held, undefined]; }
console.log("direct", direct(new Step("a")), direct(new Step("b")), direct(new Step("c")), direct(new Stop()));
console.log("local", local(new Step("a")), local(new Step("b")), local(new Step("c")), local(new Stop()));
for (const walk of [one, two, three, all, halfway, walked]) { steps = ""; const seen = starts().map((x) => walk(x)); console.log(seen.join(", "), steps); }
class Early { constructor(public name: string) {}
  own(c: number): Early | Late | undefined { return c === 0 ? new Early("x") : c === 1 ? new Late() : undefined; }
  pair(c: number): Early | Late { return c === 0 ? new Early("p") : new Late(); }
  text(c: number): Early | string { return c === 0 ? new Early("t") : "text"; }
  far(c: number): Late | string { return c === 0 ? new Late() : "far"; }
  shaped(c: number): Late | Shape { return c === 0 ? new Late() : { name: "shape", size: 2 }; }
  label(c: number): string { const it = c === 0 ? new Early("l") : new Late(); return it.name; }
  kept(c: number): string { const it = c === 0 ? new Late() : undefined; return it?.name.toUpperCase() ?? "none"; }
  shown(c: number): string { const it = c === 0 ? new Late() : c === 1 ? "s" : undefined; return typeof it === "string" ? it : it === undefined ? "u" : it.toString(); }
}
class Late { name = "late"; toString(): string { return "Late!"; } }
interface Shape { name: string; size: number }
const e = new Early("e");
const name = (x: Early | Late | Shape | string | undefined): string => x === undefined ? "undefined" : typeof x === "string" ? x : x.name;
console.log([0, 1, 2].map((c) => name(e.own(c))).join());
console.log([0, 1].map((c) => name(e.pair(c))).join(), [0, 1].map((c) => name(e.text(c))).join(), [0, 1].map((c) => name(e.far(c))).join(), [0, 1].map((c) => name(e.shaped(c))).join());
console.log([0, 1].map((c) => e.label(c)).join(), [0, 1].map((c) => e.kept(c)).join(), [0, 1, 2].map((c) => e.shown(c)).join());
class Holder { constructor(private n: number) {} get item(): First | Second | undefined { return this.n === 0 ? new First("f") : this.n === 1 ? new Second() : undefined; } step(): First | Second | undefined { return this.n === 0 ? new First("f") : this.n === 1 ? new Second() : undefined; } }
class First { constructor(public name: string) {} }
class Second { name = "second"; }
for (const n of [0, 1, 2]) console.log(new Holder(n).item?.name, new Holder(n).step()?.name);
export {};
