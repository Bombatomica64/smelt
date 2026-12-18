import { table } from "./table.ts";
export function add(): void {
  table["b"] = 2;
  delete table["a"];
}
export function drop(target: Record<string, boolean>, k: string): void {
  delete target[k];
}
