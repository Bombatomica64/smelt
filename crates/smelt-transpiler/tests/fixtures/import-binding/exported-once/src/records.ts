export const rec = { k: 1 };
export function read(): number {
  return rec.k;
}
export function bump(target: { k: number }): void {
  target.k++;
}
