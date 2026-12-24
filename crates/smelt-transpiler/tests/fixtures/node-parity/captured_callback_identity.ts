// A named closure over a callback the function only borrows.
function byKey(items: number[], getter: (n: number) => number, desc: boolean): number[] {
  const asc = (a: number, b: number) => getter(a) - getter(b);
  const dsc = (a: number, b: number) => getter(b) - getter(a);
  return items.slice().sort(desc ? dsc : asc);
}
function title(f: (a: number, b?: number) => number): string {
  return `${f.name}/${f.length}`;
}
// The callee reads the closure's name and length.
function handed(getter: (n: number) => number): string {
  const second = (a: number, b: number = 1) => getter(a) + b;
  return title(second);
}
// The function itself reads them off a local it cannot tell.
function chosen(getter: (n: number) => number, wide: boolean): string {
  const narrow = (a: number) => getter(a);
  const broad = (a: number, b: number) => getter(a) * b;
  let f: (a: number, b: number) => number = narrow;
  if (wide) f = broad;
  return `${f.name}/${f.length}/${f(2, 3)}`;
}
// Off a list and a record.
function listed(getter: (n: number) => number): string {
  const one = (a: number) => getter(a);
  const two = (a: number, b: number) => getter(a) + b;
  const all: ((a: number, b: number) => number)[] = [one, two];
  const held = { pick: two };
  return all.map((g) => `${g.name}/${g.length}`).join(",") + ` ${held.pick.name}/${held.pick.length}`;
}
// And off an erased value.
function erased(getter: (n: number) => number): string {
  const three = (a: number) => getter(a);
  const value: any = three;
  return `${value.name}/${value.length}`;
}
// Handed on under a wider signature, to a callee that does not read it.
function run(f: (a: number, b: number) => number): number {
  return f(1, 2);
}
function widened(getter: (n: number) => number): number {
  const four = (a: number) => getter(a);
  return run(four);
}
const double = (n: number) => n * 2;
console.log(byKey([3, 1, 2], double, false).join(), byKey([3, 1, 2], double, true).join());
console.log(handed(double));
console.log(chosen(double, false), chosen(double, true));
console.log(listed(double));
console.log(erased(double));
console.log(widened(double));
