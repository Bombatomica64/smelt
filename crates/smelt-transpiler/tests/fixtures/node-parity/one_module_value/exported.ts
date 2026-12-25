export const falsey: unknown[] = [[1], null, 0];
export const bag: Record<string, unknown> = { xs: [1], o: { n: 1 } };
export const any1: any = { xs: [1] };
export const typed = { xs: [1], o: { n: 1 } };
export const rows = [[1], [2]];
export const giver = { bag: () => bag, any1: () => any1, typed: () => typed, rows: () => rows };
export function own() { return [falsey[0], bag.xs, any1.xs, typed.xs, rows[0]]; }
export function whole() { return [falsey, bag, any1, typed, rows]; }
