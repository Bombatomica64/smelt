let size = 4;
export function grow(): void { size += 1; }
export const lazy = { width: () => size * 2, get size() { return size; } };
export const only = { get size() { return size; } };
export const both = { step: 2, get next() { return size + this.step; }, set next(value: number) { size = value; }, twice(): number { return size * 2; } };
