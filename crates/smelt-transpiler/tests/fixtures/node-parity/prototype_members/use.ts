export function report<T>(items: T[]): string { return `${items.first} of ${items.chunk(1).length}`; }
export const each = (xs: number[][]) => xs.map((x) => x.sum());
