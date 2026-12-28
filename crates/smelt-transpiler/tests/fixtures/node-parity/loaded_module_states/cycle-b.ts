import { a } from "./cycle-a.ts";
console.log("b runs");
export const b = "B";
export function seen(): string { return "b sees " + a; }
try { console.log(seen()); } catch (e) { console.log(e instanceof ReferenceError, (e as Error).message); }
