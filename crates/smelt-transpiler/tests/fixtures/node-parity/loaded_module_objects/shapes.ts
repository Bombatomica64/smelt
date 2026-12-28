console.log("shapes run");
export class Shape { constructor(public side: number) {} area() { return this.side * this.side; } static unit = "cm"; }
export function pair<T>(x: T): T[] { return [x, x]; }
export async function later(n: number) { return n * 2; }
export default function (s: string) { return s + "!"; }
export let fixed = 4;
export type T = string;
export interface I { a: number }
function measured(): string[] { console.log("shapes measured"); return ["m", "n"]; }
export const sizes = measured();
