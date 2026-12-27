console.log("shape runs");
export const a = "text";
export let n = 1;
export let late: string;
export function setLate(s: string) { late = s; n++; }
export const obj = { deep: { list: [1, 2, 3] } };
export enum Kind { One = 1, Two = 2 }
export interface Point { x: number }
export type Id = string | number;
export const show = (p: Point): Id => p.x;
export default class Main { hello() { return "hello"; } }
