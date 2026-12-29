// A variable that holds a function and gets another one later, given to untyped
// code: the function it holds by then, whether or not either is generic.
type Num = (value: number) => number;
type Loose = (...args: any[]) => any;
const same = <T>(value: T): T => value;
const plain = (value: number): number => value;
const call = (fn: Loose, ...args: any[]): any => fn(...args);

function stored(flag: boolean): void {
  let first: Num = (value) => value * 2;
  if (flag) first = same;
  const a: any = first;
  let second: Num = same;
  if (flag) second = (value) => value * 2;
  const b: any = second;
  let third: Num = plain;
  if (flag) third = (value) => value * 2;
  const c: any = third;
  console.log(a(4), a === same, b(4), b === same, c(4), c === plain);
}
stored(false);
stored(true);

// By a closure, and after a closure captured it.
function later(): unknown {
  let held: Num = same;
  const swap = (): void => {
    held = (value) => value * 9;
  };
  swap();
  return call(held, 2);
}
function captured(): string {
  let held: Num = same;
  const read = (): unknown => call(held, 2);
  const before = read();
  held = (value) => value * 9;
  return [before, read()].join();
}
// A closure writes what another one captured.
function swapped(): unknown {
  let held: Num = same;
  const swap = (): void => {
    held = (value) => value * 9;
  };
  const read = (): unknown => call(held, 2);
  swap();
  return read();
}
console.log(later(), captured(), swapped());

// A default a caller replaces, a method a subclass overrides, a field a method
// stores into, and an answer that is one of two.
const given = (fn: Num = same): unknown => call(fn, 4);
class Base {
  pick(): Num {
    return same;
  }
}
class Over extends Base {
  pick(): Num {
    return (value) => value * 3;
  }
}
const picked = (base: Base): unknown => call(base.pick(), 5);
class Reset {
  step: Num = same;
  swap(): void {
    this.step = (value) => value * 5;
  }
}
const branch = (flag: boolean): Num => {
  if (flag) return same;
  return (value) => value * 7;
};
const reset = new Reset();
reset.swap();
console.log(given(), given((value) => value * 2), picked(new Base()), picked(new Over()));
console.log(call(reset.step, 1), call(branch(true), 1), call(branch(false), 1));
