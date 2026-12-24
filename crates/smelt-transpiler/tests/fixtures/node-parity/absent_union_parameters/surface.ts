import type { Circle, Square } from "./shapes.ts";

export function measure(p: Circle | Square): string {
  return "a " + p.shape;
}
