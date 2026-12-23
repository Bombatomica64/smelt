import { point } from "./state.ts";
export interface Labelled {
  x: number;
  label: string;
}
export function shift(target: Labelled): void {
  target.x += 10;
}
export function bump(target: { k: number }): void {
  target.k++;
}
export const again = point;
