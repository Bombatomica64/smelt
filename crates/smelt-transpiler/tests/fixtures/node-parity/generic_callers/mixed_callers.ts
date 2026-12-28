interface Named { name: string }
function keep<T>(x: T): T { return x; }
function pairUp<T>(x: T, y: T): [T, T] { return [x, y]; }
function label<T extends Named>(x: T): T { x.name = x.name + "!"; return x; }
function mapOne<T, U>(x: T, f: (v: T) => U): U { return f(x); }
function lazyOf<U>(f: () => U): U[] { return [f()]; }
function lastOf<T>(xs: readonly T[], or?: T): T | undefined { return xs.length > 0 ? xs[xs.length - 1] : or; }
function tagged<T>(x: T | null, tag: string): { v: T | null; tag: string } { return { v: x, tag }; }
const wild: any = JSON.parse('{"name":"w","n":[1,2]}'); const loose: unknown = wild.n; const arm: number | string = wild.n.length > 1 ? "s" : 1;
const ada = { name: "ada", age: 3 }; const fn = (n: number): number => n + 1;
console.log(keep(1) + 1, keep(ada) === ada, keep(wild).name, keep(loose), keep(arm), keep(fn)(1), keep(fn) === fn, keep(null), keep(undefined));
console.log(pairUp(1, 2)[1] + 1, pairUp(wild, wild)[0] === wild, pairUp<number | string>(1, "b"));
console.log(label(ada).age, label(wild).name, wild.name, label({ name: "z", f: fn }).f(2));
console.log(mapOne(2, (v) => v * 2), mapOne(wild, (v) => v.n.length), mapOne(ada, (v) => v.name), mapOne(fn, (g) => g(5)), mapOne(3, (v) => wild), mapOne(1, () => fn)(9));
console.log(lazyOf(() => 1)[0] + 1, lazyOf(() => wild)[0] === wild, lazyOf(() => fn)[0](1), lazyOf(() => null), lazyOf(() => {}));
console.log(lastOf([1, 2])! + 1, lastOf(wild.n), lastOf([], "none"), lastOf([fn])!(4), lastOf([ada]) === ada, lastOf([[1], [2, 3]])!.length);
console.log(tagged(1, "a").v! + 1, tagged(wild, "b").v === wild, tagged(null, "c"), tagged(ada, "d").v === ada, tagged(fn, "e").v!(1));
