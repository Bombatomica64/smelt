export function pick(v: number[]): string {
  return "b:" + v.length;
}
export function conv(v: string): number;
export function conv(v: number): string;
export function conv(v: number | string): number | string {
  return typeof v === "number" ? "n" + v : v.length;
}
export function sum(a: number, b: number): number {
  return a * b;
}
export function isOne(v: unknown): v is number {
  return typeof v === "number";
}
export const now = (): string => "b";
export const LIMIT = 2;
export const TABLE = { x: 3, y: 4 };
export const LIST = [3, 4, 5];
export enum Mode {
  On = "b-on",
  Off = "b-off",
}
export interface Item {
  name: string;
}
export type Pair = { first: string; second: string };
export class Box {
  constructor(readonly v: string) {}
  get(): string {
    return "b" + this.v;
  }
}
