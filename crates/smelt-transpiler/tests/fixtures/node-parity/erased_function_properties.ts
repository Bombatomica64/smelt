// The `length` and `name` of a function read through `any` or another signature.
type Two = (a: number, b: number) => number;
function add(a: number, b = 1): number { return a + b; }
const arrow = (a: number): number => a;
const x: any = arrow;
console.log(x.name, x.length);
function erased(f: Two): any { return f; }
console.log(erased(add).name, erased(add).length, erased(add)(4, 1));
function named(f: (...a: never[]) => unknown): string { return f.name; }
console.log(named(add), named(arrow));
const list: any[] = [arrow, add, add.bind(null, 1)];
console.log(list.map((f) => f.name + f.length).join());
function erasedBound(f: Two): any { return f.bind(null, 1); }
console.log(erasedBound(add).length, erasedBound(add).name);
