import whole, { obj as o2, list as l2, level as lv2, made as m2 } from "./selfobj.ts";
let calls = 0;
function bump(): number {
  calls++;
  return calls;
}
class Made {
  constructor(public n: number) {}
}
export const obj = { k: bump(), j: 7 };
export const list = [bump(), bump()];
export let level = 1;
export const made = new Made(bump());
export function raise(): void {
  level++;
}
export function report(): string {
  return `${atLoad} | ${o2.k} ${o2 === obj} ${o2.j} ${l2.join("+")} ${l2 === list} ${lv2} ${m2.n} ${m2 === made} ${whole === obj} ${whole.j} ${calls}`;
}
export default obj;
const atLoad = `${o2.k} ${l2.length} ${o2 === obj} ${whole === obj}`;
