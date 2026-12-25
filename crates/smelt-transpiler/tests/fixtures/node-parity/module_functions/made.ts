// A closure with its own state, made for a module constant.
function makeClosure(step: number): (x: number) => number {
  let total = 0;
  return (x) => (total += x * step);
}
const f = makeClosure(1);
const g = (x: number): number => h(x) + 1;
const h = makeClosure(10);
const table = { run: makeClosure(2) };
function use(x: number): number {
  return f(x) + g(x);
}
console.log(use(1), use(2), f(3), table.run(4));
export {};
