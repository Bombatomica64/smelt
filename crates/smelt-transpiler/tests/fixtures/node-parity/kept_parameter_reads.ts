function read<K extends string>(from: Record<string, number>, key: K): number | undefined { return from[key]; }
function keysOf<T extends object>(from: T): string[] { return Object.keys(from); }
function valuesOf<T extends object>(from: T): number { return Object.values(from).length + Object.entries(from).length; }
function field<T extends object>(from: T, key: string): unknown { return (from as Record<string, unknown>)[key]; }
function fieldOr<T extends object>(from: T | null, key: string): unknown { return from === null ? "null" : (from as Record<string, unknown>)[key]; }
function cut<S extends string>(text: string, by: S): string[] { return text.split(by); }
function listAt<N extends number>(items: string[], at: N): string { return items[at]; }
function count<T extends object>(from: T): number { let n = 0; for (const key in from) n += key.length; return n; }
function has<T extends object>(from: T, key: string): boolean { return key in from; }
console.log(read({ a: 1 }, "a"), read({ a: 1 }, "b"), keysOf({ x: 1, yy: 2 }), keysOf([5, 6]), valuesOf({ x: 1 }));
console.log(field({ x: 1 }, "x"), field({ x: 1 }, "z"), fieldOr({ q: "v" }, "q"), fieldOr<{ q: string }>(null, "q"));
console.log(cut("a,b", ","), listAt(["p", "q"], 1), count({ ab: 1, c: 2 }), has({ m: 1 }, "m"), has({ m: 1 }, "n"));
function always<T>(xs: T[], by: (a: T, b: T) => number): T[] { return xs.slice().sort(by); }
console.log(always([3, undefined, 1], () => 0).length);
