// A record of a type parameter at other type arguments: its properties are converted.
interface Ev<T> { v: T; on: (x: T) => string; all: T[]; }
function lifted<T>(e: Ev<T>): Ev<T | null> { e.all.push(e.v); return e as Ev<T | null>; }
const e: Ev<number> = { v: 1, on: (x) => `n${x}`, all: [1] };
const l = lifted(e);
console.log(l.v, l.on(4), l.all.length, e.all.length);
console.log(lifted({ v: "s", on: (x: string) => x + x, all: [] }).on("a"));
