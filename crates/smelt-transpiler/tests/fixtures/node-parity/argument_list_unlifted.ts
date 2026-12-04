import * as _ from "./lib.ts";

// The key callback's parameter is the list's one element, read from the
// checker, not the whole list.
let memoCalls = 0;
const byUser = _.memo(
  (arg: { user: { id: string } }) => {
    memoCalls += 1;
    return `${arg.user.id}!`;
  },
  { key: (arg) => arg.user.id },
);
console.log(byUser({ user: { id: "a" } }), byUser({ user: { id: "b" } }), byUser({ user: { id: "a" } }), memoCalls);

// Every argument is spread into the memoized function and the default key.
const product = _.memo((a: number, b: number) => a * b);
console.log(product(3, 4), product(3, 4), product(2, 5));

const [syncErr, syncValue] = _.tryit((x: number) => x + 1)(41) as [any, number];
console.log(syncErr === undefined, syncValue);
console.log(
  _.settle([1, 2, 3], (n: number) => {
    if (n === 2) throw new Error("two");
    return n * 10;
  }).join(", "),
);

// Generic arrows that stay local closures: their lists cannot lift, and a
// call through the closure value passes every argument.
const wrapAny = <TArgs extends any[], TResult>(func: (...args: TArgs) => TResult) => {
  return function callAny(...args: any): TResult {
    return func(...args);
  };
};
const localMemo = <TArgs extends any[], TResult>(func: (...args: TArgs) => TResult) => {
  return wrapAny(func) as (...args: TArgs) => TResult;
};
const sum = localMemo((a: number, b: number) => a + b);
console.log(sum(3, 4));
