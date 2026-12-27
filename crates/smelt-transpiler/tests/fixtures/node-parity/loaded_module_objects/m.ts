export enum Kind { One = 1, Two = 2 }
export * as deep from "./inner.ts";
export { add as plus, d } from "./deep.ts";
export type T = string; export interface I { a: number }
export const re = /x/g; export const s = new Set([1, 2]); export const list = ["p", "q"];
export default { z: 1 };
let state = "new";
function measured(): string[] { return [state, "m"]; }
state = "measured";
export const sizes = measured();
console.log("m run");
