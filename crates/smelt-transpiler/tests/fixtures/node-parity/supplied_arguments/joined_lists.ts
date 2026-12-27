const a = [1, 2];
const grow = (): number => { a.push(9); return a.length; };
const x = [...a, grow(), ...a];
console.log(x.join(), a.join());
const b = [3];
const y = [...a, ...b];
y.push(7);
console.log(y.join(), a.join(), b.join());
const e: number[] = [];
const z = [...e, ...e];
z.push(1);
console.log(z.length, e.length);
const w = [0, ...b];
const v = [...b, 5];
console.log(w.join(), v.join(), b.join());
function f(p: number, q: number, r: number, s: number): string { return [p, q, r, s].join(); }
console.log((f as (...n: number[]) => string)(...a, ...b));
export {};
