import { note } from "./log.ts";
import { even } from "./even.ts";
// `even.ts` and this module import each other, and `even.ts` does nothing.
export function odd(n: number): boolean {
  return n === 0 ? false : even(n - 1);
}
note("zero " + String(odd(3)) + ";");
