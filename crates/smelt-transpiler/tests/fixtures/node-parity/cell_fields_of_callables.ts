interface Fn { (this: any, x: number): number; index: number; label: string; done: boolean }
function make(): Fn {
  const f = function (this: any, x: number): number { return (this?.base ?? 0) + x; } as Fn;
  f.index = 1; f.label = "f"; f.done = false;
  return f;
}
const fn = make();
fn.index++;
const host: { base: number; run: Fn } = { base: 10, run: fn };
host.run.index += 2;
console.log(host.run(1), fn.index, host.run.index, fn.label);
fn.done = !fn.done;
console.log(host.run.done, fn.call({ base: 5 }, 2), fn.index);
const bound = fn.bind({ base: 100 });
console.log(bound(1));
