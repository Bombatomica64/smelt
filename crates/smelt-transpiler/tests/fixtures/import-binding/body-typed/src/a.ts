import { show } from "./b.ts";
import * as util from "./util.ts";

// `b` reads these through the import cycle before this module lowers: each
// slot has the type a function body of a module gives it.
const base = 10;
function inner() {
  return { n: base + 1 };
}
function make() {
  const v = inner();
  return { n: v.n * 2, tag: "x" };
}
function mk() {
  return { n: 2, tag: "y" };
}
export let o = make();
export const u = util.make();
export default mk();

export function run(): void {
  console.log(show());
}
