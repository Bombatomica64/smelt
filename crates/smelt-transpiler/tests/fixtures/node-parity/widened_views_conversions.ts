class Some_<T> {
  value: T;
  items: T[] = [];
  constructor(value: T) { this.value = value; }
  get first(): T { return this.value; }
  or(other: Some_<T>): T { return other.value; }
}
function inside<T>(x: unknown, fallback: T): T {
  if (x instanceof Some_) {
    const s = x as Some_<T>;
    return s.value;
  }
  return fallback;
}
function closed(x: unknown): number {
  const s = x as Some_<number>;
  const read = () => s.value + 1;
  return read();
}
function local(): number {
  const p = new Some_<number>(4);
  p.value += 1;
  return p.value + p.first;
}
const mixed: Some_<number | string> = new Some_<number | string>(7);
const any: unknown = mixed;
console.log(inside<number>(any, 1), closed(any), local());
const narrow = new Some_<number>(3);
const wide: Some_<unknown> = narrow;
const strs = new Some_<string>("q");
console.log(wide.or(any as Some_<unknown>), inside<string>(strs, "z"), narrow.or(any as Some_<number>));
async function later(): Promise<Some_<number>> { return any as Some_<number>; }
later().then((s) => { s.value = 9; console.log(mixed.value, (any as Some_<number>) === s); });
function swapped(): number {
  let p = new Some_<number>(1);
  const swap = () => { const go = () => { p = any as Some_<number>; }; go(); };
  p.value = 2;
  swap();
  p.value += 1;
  return p.value + p.first;
}
function chosen(pick: boolean): number {
  let q = new Some_<number>(5);
  const own = q;
  if (pick) { q = any as Some_<number>; }
  q.value += 1;
  return q.value * 100 + own.value;
}
console.log(swapped(), chosen(false), chosen(true), mixed.value);
let kept = new Some_<number>(20);
let replaced: Some_<number> = new Some_<number>(30);
function replace(): void { replaced = any as Some_<number>; }
kept.value += 1;
replace();
replaced.value += 1;
console.log(kept.value, replaced.value, mixed.value, replaced === kept);
