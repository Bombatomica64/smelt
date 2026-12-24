// A missing element handed to a function that asks whether its parameter is
// there, in each form of the question.
class P { name = "x"; }
interface Q { n: number }
const none: P[] = [];
const some: P[] = [new P()];
const qs: Q[] = [];
function byTypeof(x: P): string { return typeof x === "undefined" ? "absent" : x.name; }
function byTypeofNot(x: P): string { return "undefined" !== typeof x ? x.name : "absent"; }
function byLooseTypeof(x: Q): string { return typeof x == "undefined" ? "absent" : `${x.n}`; }
function bySwitch(x: P): string {
  switch (typeof x) { case "undefined": return "absent"; case "object": return x.name; default: return "other"; }
}
function bySwitchValue(x: P): string { switch (x) { case undefined: return "absent"; default: return x.name; } }
function byNot(x: P): string { if (!x) { return "absent"; } return x.name; }
function byConditional(x: P): string { return x ? x.name : "absent"; }
function byAnd(x: P): string { const s = x && x.name; return s === undefined ? "absent" : s; }
function byOr(x: P): string { return (x || new P()).name + (x ? "" : " absent"); }
function byDefaulting(x: P): string { x ??= new P(); return x.name; }
function byOrAssign(x: Q): number { x ||= { n: 7 }; return x.n; }
function byDefault(x: P = new P()): string { return x.name; }
function byNumberDefault(x = 1): number { return x + 1; }
function byLooseNull(x: P): string { return x == null ? "absent" : x.name; }
for (const list of [none, some]) {
  console.log(byTypeof(list[0]!), byTypeofNot(list[0]!), bySwitch(list[0]!), bySwitchValue(list[0]!));
  console.log(byNot(list[0]!), byConditional(list[0]!), byAnd(list[0]!), byOr(list[0]!));
  console.log(byDefaulting(list[0]!), byDefault(list[0]!), byLooseNull(list[0]!));
}
const ns: number[] = [4];
console.log(byLooseTypeof(qs[0]!), byOrAssign(qs[0]!), byNumberDefault(ns[3]!), byNumberDefault(ns[0]!));
