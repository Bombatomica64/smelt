// A callable object shared by identity: called, bound, applied, mapped over, handed on.
interface Counter { (step: number): number; total: number; label?: string }
function counter(): Counter {
  const made: Counter = Object.assign((step: number): number => { made.total += step; return made.total; }, { total: 0 });
  return made;
}
const a = counter(); const b = a; a(2); b(3); console.log(a.total, b.total, a === b, a === counter());
console.log(a.call(null, 1), a.apply(null, [1]), a.bind(null, 5)(), b.total);
function run(f: (step: number) => number): number { return f(10); }
console.log(run(a), [1, 2].map(a), a.total); b.label = "l"; console.log(a.label);
const all = new Map<Counter, string>([[a, "first"]]); console.log(all.get(b), all.get(counter()));
