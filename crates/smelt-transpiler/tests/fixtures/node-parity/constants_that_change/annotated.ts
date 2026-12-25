// An exported constant holds what its declared type does, whatever its literal
// shows: an importer writes other kinds of value into it.
export const any1: any = { xs: [1] };
export const anyList: any = [1, 2];
export const bag: Record<string, unknown> = { a: 1 };
export const table: Map<string, unknown> = new Map([['a', 1]]);
export const kinds: Set<unknown> = new Set([1]);
export const either: (string | number)[] = [1, 2];
export const maybe: (number | null)[] = [1];
export const nested: unknown[][] = [[1], [2]];
export const holder: { items: unknown[]; tag?: string } = { items: [1] };
export function show() {
  return JSON.stringify([any1, anyList, bag, [...table], [...kinds], either, maybe, nested, holder]);
}
