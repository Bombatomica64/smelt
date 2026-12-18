import { tally } from "./b.ts";

export class Counter {
  static count = 1;
  static make(): Counter {
    Counter.count++;
    return new Counter();
  }
  step = 2;
}
export enum Color {
  Red = "red",
  Blue = "blue",
}
export const Box = class {
  static size = 3;
  width = 4;
};
export const Alias = Counter;
export namespace Geo {
  export const unit = 5;
  export function area(n: number): number {
    return n * n * unit;
  }
  export class Point {
    static origin = 0;
    x = 6;
  }
}
export function scaled(n: number): number {
  return n * scaled.factor;
}
scaled.factor = 7;
export const { first, second } = { first: 8, second: 9 };
export const [head, ...rest] = [10, 11, 12];
export let pending: number;
export let total = 0, label = "sum";
interface Holder {
  n: number;
}
export let holder: Holder;
export function add(n: number): number {
  total += n;
  pending = total;
  holder = { n: total };
  holder.n++;
  return total;
}
export default class {
  static tag = "anon";
  name = "default";
}
export let pick = (n: number): number => n + 1;
export function swap(): void {
  pick = (n: number): number => n * 10;
}
export function report(): string {
  return tally();
}
