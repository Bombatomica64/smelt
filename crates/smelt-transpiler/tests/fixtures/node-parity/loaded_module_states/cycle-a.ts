import { b, seen } from "./cycle-b.ts";
console.log("a runs", b);
export const a = "A" + b;
export function fromB(): string { return seen(); }
