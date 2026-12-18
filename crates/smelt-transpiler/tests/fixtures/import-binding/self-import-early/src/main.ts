import { val as v2, triple as t3 } from "./main.ts";
import { late, report } from "./later.ts";
import { useAbove as arrowsAbove, viaAlias as arrowsAlias, loaded } from "./arrows.ts";
// A body lowered before the declarations reads the declarations' bindings:
// the arrow is the same function, the object the same slot (`viaAlias` is
// not called: the object's own name reads no better from here).
function useAbove(): number {
  return triple(2) + t3(1);
}
function viaAlias(): number {
  return v2.made;
}
// The import is the declaration's binding: read before the declaration runs,
// it is in its temporal dead zone, as the declaration's own name would be.
let early = "none";
try {
  early = String(v2.made);
} catch (error) {
  early = (error as Error).name;
}
export const triple = (x: number): number => x * 3;
export const val = { made: 1 + Number("1") };
console.log(early, v2.made, v2 === val, useAbove(), t3(4), t3 === triple, typeof viaAlias);
console.log(report(), late.n);
console.log(arrowsAbove(), arrowsAlias(), loaded());
