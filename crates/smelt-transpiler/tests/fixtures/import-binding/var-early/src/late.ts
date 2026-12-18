import { late } from "./main.ts";
// Reached before `main.ts` declares `late`.
export function readLate(): string {
  return late === undefined ? "late none" : `late ${late}`;
}
console.log(readLate());
