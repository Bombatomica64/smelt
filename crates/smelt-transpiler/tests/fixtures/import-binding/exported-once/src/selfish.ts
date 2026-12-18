import { helper as twice, Box as Boxed, count as current } from "./selfish.ts";
import fallback from "./selfish.ts";
export function run(): number {
  return twice(2) + 1;
}
export function build(): Box {
  return new Boxed(3);
}
export let count = 0;
export function tally(): void {
  count++;
}
export function read(): number {
  return current;
}
export function greet(): string {
  return fallback() + "!";
}
export default function (): string {
  return "dflt";
}
export function helper(x: number): number {
  return x * 10;
}
export class Box {
  constructor(public v: number) {}
  label(): string {
    return "box" + this.v;
  }
}
