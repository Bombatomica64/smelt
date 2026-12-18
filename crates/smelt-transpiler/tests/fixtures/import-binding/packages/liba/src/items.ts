export function pick(v: number[]): string {
  return "a:" + v.length;
}
export function conv(v: number): number;
export function conv(v: string): string;
export function conv(v: number | string): number | string {
  return typeof v === "number" ? v + 1 : v + "!";
}
export function sum(...n: number[]): number {
  return n.reduce((left, right) => left + right, 0);
}
export function isOne(v: unknown): v is string {
  return typeof v === "string";
}
export const now = (): string => "a";
export const LIMIT = 1;
export const TABLE = { x: 1, y: 2 };
export const LIST = [1, 2];
export enum Mode {
  On = "a-on",
  Off = "a-off",
}
export interface Item {
  id: number;
  tag: string;
}
export type Pair = { left: number; right: number };
export class Box {
  constructor(readonly v: number) {}
  get(): string {
    return "a" + this.v;
  }
}
