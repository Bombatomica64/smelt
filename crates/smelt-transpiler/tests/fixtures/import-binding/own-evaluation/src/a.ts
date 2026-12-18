import { callDefault, show } from "./b.ts";

export class Box {
  static n = 1;
}

// `b` reads what this module declares below, while this module runs.
try {
  show();
} catch (e) {
  console.log("show threw", e instanceof ReferenceError);
}
try {
  callDefault();
} catch (e) {
  console.log("default threw", e instanceof ReferenceError);
}
// And so does a function of this module.
try {
  readLate();
} catch (e) {
  console.log("local threw", e instanceof ReferenceError);
}

// Named and handed over, not called: its body may run from here on, so its
// read of `NAMED` is checked, and never throws here.
const registry = { named };
test(() => named());

function test(run: () => number): string {
  return typeof run;
}

export const K = 5;
const NAMED = 3;

function named(): number {
  return NAMED;
}

const LATE = 2;

function readLate(): number {
  return LATE;
}

export const A = Box;

function one(): number {
  return 1;
}

export default one;

show();
console.log(callDefault(), readLate(), registry.named());
