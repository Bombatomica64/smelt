export interface Options { a: number }
export function describe(o: Options): string { return Object.entries(o).map(([k, v]) => `${k}=${v}`).join(); }
