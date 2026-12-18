import { bLog, bLate, readK } from "./b.ts";
import { cLog, cLate } from "./c.ts";

export const N = 3;
export const LIST = [1, 2];
export let count = 1;
export class Tree {
  static n = 1;
}
export var v = 4;
export var o: { k: number } = { k: 5 };
export function f(): number {
  return 6;
}
export enum E {
  A = 1,
}
export namespace NS {
  export const x = 7;
}
export function logs(): string {
  return [...bLog, ...cLog].join("\n");
}
export function lateReads(): string {
  return [N, LIST.length, count, Tree.n, v, o.k, E.A, NS.x, readK(), bLate(), cLate()].join(" ");
}
