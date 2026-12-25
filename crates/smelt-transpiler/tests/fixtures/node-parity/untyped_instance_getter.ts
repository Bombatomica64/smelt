// The getter of a class runs where it is read, also when the instance is untyped.
let n = 0;
class K { m = 1; get v() { n += 100; return n; } }
const k: any = new K();
const pair = (x: unknown, y: unknown) => console.log(x, y);
pair(k.v, n);
pair(n, k.v);
pair(k.v === k.v, n);
export {};
