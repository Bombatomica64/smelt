import { log } from "./log.ts";
import { factor } from "./dep.ts";
log("lazy runs");
export let count = 0;
export function bump(): void { count += 1; }
export function double(n: number): number { return n * factor; }
export function first<T>(items: T[]): T { return items[0]!; }
export class Shape {
  side: number;
  constructor(side: number) { this.side = side; }
  area(): number { return this.side * this.side; }
}
export default "the default";
