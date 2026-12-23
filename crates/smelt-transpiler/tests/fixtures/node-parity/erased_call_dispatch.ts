// Calls on values typed `any`: every kind of callable runs, with its arguments and its result, and what the callee
// throws reaches the caller unchanged.
export {};

function attempt(run: () => unknown): string {
  try {
    return String(run());
  } catch (error) {
    return error instanceof Error ? `threw ${error.name}: ${error.message}` : `threw ${String(error)}`;
  }
}
function call(callee: any, ...args: number[]): string {
  return attempt(() => callee(args[0], args[1]));
}

const add = (a: number, b: number): number => a + b;
const labelled = Object.assign((a: number, b: number): number => a * b, { label: "times" });
interface Counter {
  (step: number): number;
  total: number;
}
function makeCounter(start: number): Counter {
  let total = start;
  const step = (amount: number): number => {
    total += amount;
    return total;
  };
  return Object.assign(step, { total: start });
}
const counter = makeCounter(10);

console.log(call(add, 2, 3), call(labelled, 2, 3), call(counter, 5), call(counter, 5), counter.total);
const holder: any = { run: labelled, list: [add, labelled], nested: { counter } };
console.log(attempt(() => holder.run(4, 5)), attempt(() => holder.list[1](6, 7)), attempt(() => holder.nested.counter(1)));
console.log((labelled as any).label, holder.run.label);

class Refused extends Error {
  name = "Refused";
}
const fails = (): number => {
  throw new Refused("no");
};
const failing = Object.assign((): number => {
  throw "text";
}, { label: "failing" });
console.log(call(fails), call(failing));
const thrower: any = { fails, failing };
console.log(attempt(() => thrower.fails()), attempt(() => thrower.failing()));

function direct(callee: any): string {
  try {
    callee();
    return "returned";
  } catch (error) {
    return `caught ${error instanceof Refused} ${String(error)}`;
  }
}
console.log(direct(fails), direct(failing), direct(add), direct(3), direct({ run: add }));
