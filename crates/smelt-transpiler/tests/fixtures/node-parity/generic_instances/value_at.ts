type Step<T> = (item: T) => T;
const same = <T>(item: T): T => item;
function pair<T>(item: T): [T, T] { return [item, item]; }
function stepFor<S>(on: boolean): Step<S> { return same; }
function twice<T>(n: T, f: (x: T) => T): T { return f(f(n)); }
function apply<A, B>(value: A, f: (x: A) => B): B { return f(value); }
interface Rule<V> { run: Step<V>; name: string }
function ruleOf<V>(name: string): Rule<V> { return { run: same, name }; }
const byName: Record<string, Step<number>> = { same, plus: (n) => n + 1 };
console.log(stepFor<number>(true)(3), stepFor<string>(true)("a"), stepFor<{ id: number }>(false)({ id: 4 }));
console.log(stepFor<number>(true) === stepFor<number>(false), same === same);
const a: Step<number> = same; const b: Step<number> = same; const c: Step<string> = same;
console.log(a === b, (a as unknown) === (c as unknown), (a as unknown) === (same as unknown));
console.log(twice(2, same), twice("x", same), apply(5, pair), apply({ k: "v" }, pair), [1, 2].map(same), ["p"].map(pair));
console.log(ruleOf<number>("n").run(9), ruleOf<string>("s").run("t"), byName["same"](1), byName["plus"](1), same.length, pair.name);
const who = { n: 1 }; const got = stepFor<{ n: number }>(true)(who); got.n = 7; console.log(who.n, got === who);
