import { Leaf, odd, label } from "./b.ts";

export function even(n: number): boolean {
  return n === 0 ? true : odd(n - 1);
}
export const twice = (n: number): number => n * 2;
export const NAME = "node";
export const LIST = [1, 2, 3];
export const TABLE = { x: 1, y: 2 };
export enum Mode {
  On = "on",
  Off = "off",
}
export function isText(v: unknown): v is string {
  return typeof v === "string";
}
export function pick(v: string): string;
export function pick(v: number): number;
export function pick(v: string | number): string | number {
  return v;
}
export class Tree {
  kids: Leaf[] = [];
  add(leaf: Leaf): void {
    this.kids.push(leaf);
  }
  size(): number {
    return this.kids.length;
  }
}
export function show(): string {
  return label();
}
