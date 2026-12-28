/** The functions of `Math` that take more than one number, as values. */
const { pow, atan2, imul, hypot, clz32 } = Math;
console.log(pow(2, 10), atan2(1, 1), imul(3, 4), hypot(3, 4), hypot(), hypot(2, 3, 6), clz32(1));
const table: Record<string, (a: number, b: number) => number> = { pow: Math.pow, hypot: Math.hypot };
console.log(table["pow"]!(3, 2), table["hypot"]!(6, 8), [1, 2, 3].map(Math.clz32), [[2, 3], [3, 2]].map(([a, b]) => Math.pow(a!, b!)));
const any: any = Math.pow; console.log(typeof any, any(2, 3), Math.pow.name, Math.pow.length);
export {};
