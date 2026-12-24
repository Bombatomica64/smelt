// A default of a type parameter is taken for `undefined` only, passed or left out.
function made<T>(x: T = 7 as T): T { return x; }
function second<T>(x: T, y: T = x): T { return y; }
function kept<T>(x: T | undefined = 7 as T): T | undefined { return x; }
let v: number | undefined;
let w: number | null | undefined;
let n: number | null = null;
console.log(made(v), made(w), made(n), made<number>(), made(3));
w = null; console.log(made(w)); w = 4; console.log(made(w)); v = 5; console.log(made(v));
console.log(second<number | null>(1, null), second<number | null | undefined>(1, undefined), second<number | null>(null));
console.log(kept<number | null>(null), kept<number | null>(undefined), kept(v));
class Keep<T> { made(x: T = 8 as T): T { return x; } }
const k = new Keep<number | null | undefined>();
console.log(k.made(undefined), k.made(null), k.made(), k.made(1));
