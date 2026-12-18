import { late as mine } from "./later.ts";
let early = "none";
try {
  early = String(mine.n);
} catch (error) {
  early = (error as Error).name;
}
export const late = { n: [3].length };
export function report(): string {
  return `${early} ${mine.n} ${mine === late}`;
}
