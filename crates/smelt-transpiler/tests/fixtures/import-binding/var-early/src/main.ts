import { readLate } from "./late.ts";
// A `var` read before its declaration runs is `undefined`; a type that says so
// keeps the read faithful.
function f(): number | undefined {
  return x;
}
function g(): string {
  return x === undefined ? "none" : String(x);
}
console.log(String(f()), g());
var x: number | undefined = 5;
console.log(String(f()), g());
console.log(readLate());
export var late: number | undefined = 3;
console.log(readLate());
