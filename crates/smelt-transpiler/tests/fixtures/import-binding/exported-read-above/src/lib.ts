// Bodies standing ABOVE the exported bindings they read, called once the
// module has evaluated: each reads the initialized binding.
import { obj as o2, arr as a2 } from "./lib.ts";
let c = 0;
function helper(): number {
  c++;
  return c;
}
class Box {
  constructor(public n: number) {}
}
export function readAbove(): string {
  return [obj.made, arr.length, arr[0], inst.n, called, map.get("a"), set.has(2), lv, spec.k, dflt.d].join("/");
}
export const arrowAbove = (): string => `${obj.made} ${arr.length} ${inst.n}`;
export class Reader {
  read(): string {
    return `${obj.made} ${arr[1]} ${map.size}`;
  }
}
export namespace Ns {
  export function read(): string {
    return `${obj.made} ${set.size} ${nsOnly.q}`;
  }
}
export function aliasAbove(): string {
  return [o2.made, a2.length, o2 === obj, a2 === arr].join("/");
}
// Called while the module evaluates, before the declarations ran.
let early = "none";
try {
  early = readAbove();
} catch (error) {
  early = error instanceof ReferenceError ? "ReferenceError" : "other";
}
export const obj = { made: helper() };
export const arr = [helper(), helper()];
export const inst = new Box(helper());
export const called = helper() * 10;
export const map = new Map<string, number>([["a", helper()]]);
export const set = new Set<number>([helper(), 2]);
export let lv = 1;
const spec = { k: helper() };
export { spec };
const dflt = { d: helper() };
export default dflt;
export const nsOnly = { q: helper() };
export function bump(): void {
  lv = 5;
}
export function earlyRead(): string {
  return early;
}
