import type { E } from "./shapes.ts";
export type { E as Shape } from "./shapes.ts";
export function grow(e: E): E {
  return { k: "g", o: e };
}
export function total(e: E): number {
  return e.k === "n" ? e.v : total(e.o);
}
