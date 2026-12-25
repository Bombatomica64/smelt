// A `Map` made at module level is one `Map`, read by functions.
const table = new Map([['a', 'x'], ['b', 'y']]);
const sizes: ReadonlyMap<string, number> = new Map([['one', 1], ['two', 2]]);
export const open = new Map<string, number>([['k', 1]]);
export function look(key: string) { return table.get(key) ?? key; }
export function both() { return [...table.keys(), ...sizes.values()]; }
export function walk() { let out = ''; for (const [key, value] of table) out += key + value; table.forEach((value, key) => { out += value + key; }); return out; }
export const total = [...sizes].length;
export function copy() { const next = new Map(table); next.set('c', 'z'); return [next.size, table.size, table.has('c')]; }
export function same() { return table === table; }
