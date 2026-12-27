// Only methods decide how these callbacks are called.
type Step = (x: number) => number;
class Runner {
  static run<T>(fns: ((x: T) => T)[], x: T): T { let v = x; for (let i = 0; i < fns.length; i++) v = fns[i](v); return v; }
  go<T>(fns: ((x: T) => T)[], x: T): T { let v = x; for (let i = 0; i < fns.length; i++) v = fns[i](v); return v; }
}
const grow: Step[] = [];
grow.push((x) => { if (grow.length < 3) grow.push((y) => y + 10); return x + 1; });
console.log(new Runner().go(grow, 0), grow.length);
