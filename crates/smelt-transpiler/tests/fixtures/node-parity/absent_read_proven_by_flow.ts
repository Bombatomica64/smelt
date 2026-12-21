// Reads Smelt proves from the flow inside the reading function: the path
// that reaches the read has assigned the binding, or has left first.
function f(early: boolean): number { if (early) { return 0; } return x; }
console.log(f(true));
var x = 5;
console.log(f(false));

let guarded: number;
function lazy(): number { guarded ??= 11; return guarded; }
console.log(lazy());
function checked(): number {
  if (guarded === undefined) { throw new Error("unset"); }
  return guarded;
}
console.log(checked());

let late: number;
function orZero(): number {
  if (typeof late === "undefined") { return 0; }
  return late;
}
console.log(orZero());
late = 4;
console.log(orZero());
