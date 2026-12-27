// Every way an argument reaches a function held at another function type.
type Rest = (...args: number[]) => string;
type Mixed = (first: number, ...rest: number[]) => string;
type Fixed = (a: number, b: number, c: number) => string;
const optional = (a: number, b?: number): string => `${a}/${b === undefined ? "none" : b}`;
const defaulted = (a: number, b: number = 9): string => `${a}/${b}`;
const collects = (...all: number[]): string => all.map((n) => n + 1).join("+");
const tail = (a: number, ...more: (number | undefined)[]): string => `${a}:${more.length}:${more.join("|")}`;
function lend(run: Rest): string {
  return run(1) + " " + run(1, 2) + " " + run(1, 2, 3);
}
function lendMixed(run: Mixed): string {
  return run(1) + " " + run(1, 2, 3);
}
function lendFixed(run: Fixed): string {
  return run(1, 2, 3);
}
for (const run of [optional, defaulted, collects, tail] as Rest[]) {
  console.log(run(4), run(4, 5), run(4, 5, 6), lend(run));
}
console.log(lend(optional), lend(defaulted), lend(collects), lend(tail));
console.log(lendMixed(optional), lendMixed(defaulted), lendMixed(collects), lendMixed(tail));
console.log(lendFixed(optional), lendFixed(defaulted), lendFixed(collects), lendFixed(tail));
const held: { rest: Rest; mixed: Mixed; fixed: Fixed } = { rest: optional, mixed: tail, fixed: collects };
console.log(held.rest(7), held.rest(7, 8), held.mixed(7, 8, 9), held.fixed(7, 8, 9));
const fails = (n: number): string => {
  if (n > 1) throw new Error(`no ${n}`);
  return "ok";
};
const silent: (n: number) => void = fails;
silent(1);
try {
  silent(2);
} catch (error) {
  console.log((error as Error).message);
}
const never = (): never => {
  throw new Error("never");
};
const asNumber: () => number = never;
try {
  asNumber();
} catch (error) {
  console.log((error as Error).message);
}
const nothing: () => unknown = () => {
  console.log("called");
};
console.log(nothing());
