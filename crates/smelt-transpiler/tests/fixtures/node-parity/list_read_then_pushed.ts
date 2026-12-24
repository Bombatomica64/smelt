// A list that came from one of two places is pushed to: only the place it came from changes.
function either(on: boolean): string {
  const table: Record<string, number[]> = { a: [1] };
  const fresh: number[] = [9];
  const list = on ? table["a"]! : fresh;
  list.push(2);
  return JSON.stringify([table, fresh]);
}
console.log(either(true), either(false));
function late(on: boolean): string {
  const table: Record<string, number[]> = { a: [1] };
  let list: number[] = [];
  if (on) { list = table["a"]!; }
  list.push(2);
  table["a"] = [7];
  list.push(3);
  return JSON.stringify([table, list]);
}
console.log(late(true), late(false));
function replacedAfterRead(): string {
  const table: Record<string, number[]> = { a: [1] };
  const list = table["a"]!;
  table["a"] = [7];
  list.push(3);
  delete table["a"];
  list.push(4);
  return JSON.stringify([table, list]);
}
console.log(replacedAfterRead());
function keyMoved(): string {
  const table: Record<string, number[]> = { a: [1], b: [2] };
  let k = "a";
  const list = table[k]!;
  k = "b";
  list.push(3);
  return JSON.stringify(table);
}
console.log(keyMoved());
function erased(o: any, on: boolean): string {
  const fresh: any[] = [9];
  const list = on ? o.xs : fresh;
  list.push(2);
  (o.ys ??= []).push(1);
  (o.ys ??= []).push(2);
  return JSON.stringify([o, fresh]);
}
console.log(erased({ xs: [1] }, true), erased({ xs: [1] }, false));
interface Holder { xs?: number[] }
function field(h: Holder, on: boolean): string {
  const fresh: number[] = [];
  const list = on ? h.xs ?? fresh : fresh;
  list.push(4);
  (h.xs ??= []).push(5);
  const held = h.xs;
  h.xs = [];
  held.push(6);
  return JSON.stringify([h, fresh, held]);
}
console.log(field({ xs: [1] }, true), field({ xs: [1] }, false), field({}, true));
// The same through a variable a closure replaces.
function shared(): string {
  let o: any = {};
  const reset = (): void => { o = { ys: [8] }; };
  const add = (n: number): number => (o.ys ??= []).push(n);
  add(1); reset(); add(2);
  return `${add(3)} ${JSON.stringify(o)}`;
}
console.log(shared());
