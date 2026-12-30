export {};
interface Size { width: number; height: number }
const wide = { width: 1, height: 2, depth: "deep" };
const size: Size = wide;
function read(o: Size | undefined, key: string): unknown { return o?.[key as keyof Size]; }
for (const key of ["width", "depth", "none"]) console.log(read(size, key), read(undefined, key));
for (const key of Object.keys(size) as (keyof Size)[]) console.log(key, size?.[key]);

// A record that owns only what it declares.
interface Pair { left: number; right: number }
function side(pair: Pair | null, key: keyof Pair): number | undefined { return pair?.[key]; }
const pair: Pair = { left: 3, right: 4 };
for (const key of ["left", "right"] as const) console.log(side(pair, key), side(null, key), pair?.[key]);
