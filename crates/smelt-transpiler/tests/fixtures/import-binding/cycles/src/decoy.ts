export function even(n: number): string {
  return "decoy " + n;
}
export const twice = (n: number): number => n * 20;
export const NAME = "decoy";
export const LIST = [0];
export const TABLE = { x: 10, y: 20 };
export function isText(v: unknown): v is number {
  return typeof v === "number";
}
export function pick(v: number): string {
  return "decoy " + v;
}
export class Tree {
  size(): string {
    return "decoy";
  }
}
