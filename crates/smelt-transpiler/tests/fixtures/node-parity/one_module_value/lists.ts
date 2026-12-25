export const prims: unknown[] = [1, 'a', null];
export const empty: unknown[] = [];
export const kinds: any[] = [1, 2];
export const uniq: Set<unknown> = new Set<unknown>([1, 'a']);
export function all() { return [prims, empty, kinds, uniq]; }
