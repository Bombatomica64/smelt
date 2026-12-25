// Beside a getter a missing key still takes its fallback, and the getter of a key
// that is there runs once.
let n = 0;
const typed: Record<string, number> = { get t() { return ++n; }, get zero() { n += 10; return 0; }, u: 3 };
const other = (): number => { n += 100; return n; };
console.log(typed.none ?? typed.u, typed.none || typed.u, n);
console.log(typed.t ?? n, typed.none ?? typed.t, n);
console.log(typed.zero ?? other(), typed.zero || other(), n);
console.log(typed.u ?? typed.t, typed.t ?? typed.t, n);
const { t = other(), none = other() } = typed;
console.log(t, none, n);
const at = (key: string): number => typed[key] ?? other();
console.log(at("t"), at("q"), at("zero"), n);
export {};
