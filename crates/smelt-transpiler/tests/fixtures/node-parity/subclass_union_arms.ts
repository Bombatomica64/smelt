// Arms whose classes extend one another, and a step on a value with no arm.
class Base {
  n: number;
  constructor(n: number) { this.n = n; }
  valueOf(): number { return this.n; }
  toString(): string { return "base"; }
}
class Derived extends Base {
  valueOf(): number { return this.n * 100; }
  toString(): string { return "derived"; }
}
class Label { t: string; constructor(t: string) { this.t = t; } toString(): string { return "label " + this.t; } }
class Loud extends Label { toString(): string { return "LOUD " + this.t; } }
interface Slot { v: Base | Derived | number }
interface Wrote { v: Label | Loud | string | number }
function add(o: Slot, k: Slot, next: Base | Derived | number): string {
  if (typeof o.v === "number") { k.v = next; o.v += 1; }
  return String(o.v);
}
function join(o: Wrote, k: Wrote, next: Label | Loud | string): string {
  if (typeof o.v === "number") { k.v = next; (o.v as Label | Loud | string | number) += "!"; }
  return String(o.v);
}
function text(o: Wrote, k: Wrote, next: Label | Loud): string {
  if (typeof o.v === "number") { k.v = next; return String(o.v) + ` ${o.v}`; }
  return "";
}
const s: Slot = { v: 1 };
console.log(add(s, s, new Base(2)));
s.v = 1; console.log(add(s, s, new Derived(2)));
s.v = 1; console.log(add(s, s, 7));
const w: Wrote = { v: 1 };
console.log(join(w, w, new Label("a")));
w.v = 1; console.log(join(w, w, new Loud("b")));
w.v = 1; console.log(join(w, w, "c"));
w.v = 1; console.log(text(w, w, new Label("d")));
w.v = 1; console.log(text(w, w, new Loud("e")));
// The base has only a text, the class that extends it a number too.
class Plain { t: string; constructor(t: string) { this.t = t; } toString(): string { return "plain " + this.t; } }
class Counted extends Plain { valueOf(): number { return 40; } }
interface Told { v: Plain | Counted | string | number }
function tell(o: Told, k: Told, next: Plain | Counted): string {
  if (typeof o.v === "number") { k.v = next; (o.v as Plain | Counted | string | number) += "?"; }
  return String(o.v);
}
function less(o: Told, k: Told, next: Plain | Counted): string {
  if (typeof o.v === "number") { k.v = next; o.v -= 1; }
  return String(o.v);
}
const p: Told = { v: 1 };
console.log(tell(p, p, new Plain("a")));
p.v = 1; console.log(tell(p, p, new Counted("b")));
p.v = 1; console.log(less(p, p, new Plain("c")));
p.v = 1; console.log(less(p, p, new Counted("d")));
