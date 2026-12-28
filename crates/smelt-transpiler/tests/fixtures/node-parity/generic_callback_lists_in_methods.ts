// The same through methods, static methods, a generic caller and a list of lists.
type Step = (x: number) => number;
class Bus<S> {
  seed: S;
  constructor(seed: S) { this.seed = seed; }
  on<T>(fns: ((x: T) => T)[], fn: (x: T) => T): number { fns.push(fn); return fns.length; }
  own(fns: ((x: S) => S)[]): number { fns.push((x) => x); return fns.length; }
  static run<T>(fns: ((x: T) => T)[], x: T): T { let v = x; for (let i = 0; i < fns.length; i++) v = fns[i](v); return v; }
}
const steps: Step[] = [(x) => x + 1];
const bus = new Bus(1);
console.log(bus.on(steps, (x) => x * 2), steps.length, steps.map((f) => f(5)));
console.log(bus.own(steps), steps.length);
const grow: Step[] = [];
grow.push((x) => { if (grow.length < 3) grow.push((y) => y + 10); return x + 1; });
console.log(Bus.run(grow, 0), grow.length);
function outer<U>(fns: ((x: U) => U)[], x: U): U { const b = new Bus("s"); b.on(fns, (v) => v); return Bus.run(fns, x); }
console.log(outer(steps, 1), steps.length);
function nested<T>(all: ((x: T) => T)[][], fn: (x: T) => T): number { all[0].push(fn); return all.length; }
const both: Step[][] = [steps];
console.log(nested(both, (x) => x + 100), steps.length, steps[steps.length - 1](1));
function maybe<T>(fns: ((x: T) => T)[] | undefined, fn: (x: T) => T): void { fns?.push(fn); }
maybe(steps, (x) => x); maybe<number>(undefined, (x) => x);
console.log(steps.length);
const names: ((x: string) => string)[] = [];
console.log(bus.on(names, (s) => s + "."), names.length, names[0]("n"));
