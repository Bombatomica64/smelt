import { odd } from "./zero.ts";
export function even(n: number): boolean {
  return n === 0 ? true : odd(n - 1);
}
