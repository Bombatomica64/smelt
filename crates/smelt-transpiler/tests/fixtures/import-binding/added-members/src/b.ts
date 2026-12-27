import { Point } from "./a.ts";
import type { Box } from "./a.ts";
export type Tag = "hot" | "cold";
export interface Sized { size: number }
declare module "./a.ts" {
  interface Point { label?: string }
  interface Box<T> extends Sized { tag: Tag; show(v: T): string }
}
export function boxed(n: number): Box<number> { return { value: n, size: 1, tag: "hot", show(v) { return `${this.tag}:${v}`; } }; }
export function named(x: number): Point { const p = new Point(x); p.label = `p${x}`; return p; }
export class Tree<T> { items: T[] = []; }
