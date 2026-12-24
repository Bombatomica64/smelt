// A nullable parameter binds `T` from the object inside it, and the result keeps its type.
type U = number | string;
interface Box<T> { v: T }
interface Two<T> { v: T; w?: T }
function unbox<T>(b: Box<T> | null): T | null { return b ? b.v : null; }
function maybe<T>(b: Box<T>): T | undefined { return b.v; }
function other<T>(b: Two<T>, k: boolean): T | null { return k ? b.v : (b.w ?? null); }
function wide(b: { v: U }): U | null { return b.v; }
console.log(unbox({ v: 1 }), unbox({ v: null }), unbox<string>(null), maybe({ v: "a" }), maybe({ v: undefined }));
console.log(unbox<number | null>({ v: null }) === null, unbox<number | undefined>({ v: undefined }) === undefined);
console.log(other({ v: 1 }, false), other({ v: 1, w: 2 }, false), other<U>({ v: "s" }, true), wide({ v: 3 }), wide({ v: "x" }));
interface Pair<T> { v: T; w?: T }
const b: Pair<number | null> = { v: null };
console.log(b.v, b.w);
function plain<T>(p: Pair<T>): T | null { return p.v; }
function second<T>(p: Pair<T>): T | undefined { return p.w; }
console.log(plain(b) === null, plain<number | null>({ v: null, w: 3 }) === null, second(b) === undefined);
console.log(second<number | null>({ v: 1, w: null }) === null, second({ v: 1, w: 2 }), plain({ v: 1 }) === 1);
