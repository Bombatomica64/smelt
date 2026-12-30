// A flag that is tested again where its answer is known.
function two(flag: boolean, log: string[]): string {
  log.push(flag ? "a" : "b");
  log.push("between");
  if (flag) log.push("c");
  return flag ? "yes" : "no";
}
const log: string[] = [];
console.log(two(true, log), two(false, log), log);

// The flag is a variable that changes between the tests.
function changing(n: number): string {
  let big = n > 3;
  let text = big ? "big" : "small";
  if (n % 2 === 0) big = !big;
  text += big ? " big" : " small";
  return text;
}
console.log([1, 2, 5, 6].map(changing));

// It is written by a closure in between.
function through(run: (f: () => void) => void): string {
  let on = false;
  const flip = () => {
    on = !on;
  };
  const before = on ? "on" : "off";
  run(flip);
  return before + (on ? "on" : "off");
}
console.log(through((f) => f()), through(() => {}));

// Nested tests, and a third way in that knows nothing.
function nested(a: boolean, b: boolean): number {
  let n = 0;
  if (a) {
    n += b ? 1 : 2;
    n += b ? 10 : 20;
  }
  n += a ? 100 : 200;
  if (b) return n;
  return a ? -n : n;
}
console.log(nested(true, true), nested(true, false), nested(false, true), nested(false, false));

// In a loop each turn has an answer of its own.
function turns(values: number[]): string {
  let text = "";
  for (const value of values) {
    const odd = value % 2 === 1;
    text += odd ? "<" : "[";
    text += value;
    text += odd ? ">" : "]";
    if (odd && value > 4) break;
  }
  return text;
}
console.log(turns([1, 2, 3, 4, 5, 6]));

// A throw between the tests.
function thrown(flag: boolean): string {
  let text = flag ? "t" : "f";
  try {
    if (flag) throw new Error("x");
    text += "0";
  } catch {
    text += flag ? "T" : "F";
  } finally {
    text += flag ? "1" : "2";
  }
  return text;
}
console.log(thrown(true), thrown(false));
