// Only a type: `shapes.ts` lowers after this module.
import type { Named, Shape } from "./shapes.ts";

export function sides(shape?: Shape) {
  return shape?.sides ?? 0;
}
export function count(shape?: Shape) {
  const lengths = shape?.lengths ?? [];
  return lengths.length;
}
export function named(shape?: Shape) {
  return shape?.names.get("a") ?? 7;
}
export function beside(shape?: Shape) {
  return shape?.other?.sides ?? 8;
}
export function half(shape?: Shape) {
  return shape?.half ?? 9;
}
export function title(shape?: Named) {
  return shape?.title ?? "none";
}
export function inherited(shape?: Named) {
  return shape?.sides ?? 10;
}
export function sum(shape: Shape) {
  const sides = shape.sides;
  const lengths = shape.lengths;
  return sides + lengths.length + shape.half;
}
