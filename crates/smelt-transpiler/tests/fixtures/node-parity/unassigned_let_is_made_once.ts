// A module `let` that nothing assigns again is made once, as a `const` is, also
// when a function reads it and its initializer calls a function.
let calls = 0;
function makeUnknown(): unknown {
  calls += 1;
  return { n: calls };
}
function makeAny(): any {
  calls += 1;
  return { n: calls };
}
let own = makeUnknown();
export let shared = makeUnknown();
export var old = makeAny();
let typed: unknown = makeUnknown();
function read(): unknown[] {
  return [own, shared, old, typed];
}
function sum(): number {
  return (own as { n: number }).n + (shared as { n: number }).n + old.n + (typed as { n: number }).n;
}
console.log(sum(), sum(), calls);
const first = read();
console.log(read().every((value, index) => value === first[index]), calls);
