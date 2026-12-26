type Fn = (...xs: number[]) => number;
const sum: Fn = (...xs) => { let t = 0; for (const x of xs) t += x; return t; };
const a = [1, 2, 3];
function go(f: Fn | undefined, g: Fn): number { return (f ?? g)(...a); }
console.log(go(undefined, sum), go((...xs) => xs.length, sum));
const pick = (big: boolean): Fn => big ? sum : (...xs) => -xs.length;
console.log(pick(true)(...a), pick(false)(0, ...a), (a.length > 2 ? sum : pick(false))(...a, 4));
const o: { f?: Fn } = {}; console.log((o.f || sum)(...a, ...a));
type Two = (x: number, y: number) => string;
const join: Two = (x, y) => `${x}/${y}`; const swap: Two = (x, y) => `${y}/${x}`;
const pair: [number, number] = [7, 8];
function two(f: Two | null, swapped: boolean): string { return (f ?? (swapped ? swap : join))(...pair); }
console.log(two(null, true), two(null, false), two((x) => String(x), true));
const loose: any = null; const other: any = (...xs: any[]) => xs.length;
console.log((loose ?? other)(...a, "x"));
type Mixed = (label: string, ...xs: number[]) => string;
const mixed: Mixed = (label, ...xs) => label + xs.join();
console.log((a.length > 0 ? mixed : mixed)("n", ...a, 9));
const written: Fn = (...xs) => { xs.push(1); return xs.length; };
console.log((o.f ?? written)(...a), a);
const count: any = (...xs: any[]) => xs.length;
console.log(count(...a, "x"), count("y", ...a), count(...a, ...a), count(...a));
