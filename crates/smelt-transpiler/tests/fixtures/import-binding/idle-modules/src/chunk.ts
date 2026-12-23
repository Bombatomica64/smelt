import { width } from "./first.ts";
// Named as its module is.
export function chunk(items: number[]): number[] {
  return items.slice(0, width);
}
