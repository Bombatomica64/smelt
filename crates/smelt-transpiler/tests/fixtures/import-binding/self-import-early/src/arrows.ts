import { triple as t3 } from "./arrows.ts";
// The module's only binding is an arrow a body above it calls: lowered ahead
// of its statement, it is the same function under either name.
export function useAbove(): number {
  return triple(2) + t3(1);
}
export const triple = (x: number): number => x * 3;
export function viaAlias(): string {
  return `${t3(4)} ${t3 === triple}`;
}
const atLoad = `${t3(5)} ${t3 === triple}`;
export function loaded(): string {
  return atLoad;
}
