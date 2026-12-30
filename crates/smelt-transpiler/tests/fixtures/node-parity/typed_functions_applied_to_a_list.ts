// `apply` with a list, in a program with nothing else untyped.
function add(a: number, b: number): number { return a * 10 + b; }
const held: { f: (...n: number[]) => number } = { f: (...n) => n.reduce((a, b) => a + b, 0) };
const list = [1, 2, 3];
console.log(held.f.apply(undefined, list), add.apply(undefined, [4, 5]), held.f(...list));
export {};
