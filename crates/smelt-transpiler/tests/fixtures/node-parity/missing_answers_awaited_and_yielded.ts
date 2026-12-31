// An element that is not there comes out of an async function, a generator, a field of a record and one of a class.
type Keep<T, S extends T> = (value: T) => value is S;
const two = (value: number[]): value is [number, number] => value.length === 2;
const rows = [[1, 2], [3]];
async function awaited<T, S extends T>(items: T[], i: number, keep: Keep<T, S>): Promise<S | string> {
  const get = async (at: number): Promise<T> => items[at];
  const row = await get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
async function awaitedOn<T, S extends T>(items: T[], i: number, keep: Keep<T, S>): Promise<S | string> {
  const get = async (at: number): Promise<T> => items[at];
  const on = async (at: number): Promise<T> => await get(at);
  const row = await on(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
function thrown<T, S extends T>(items: T[], i: number, keep: Keep<T, S>): S | string {
  function* each(at: number): Generator<T> { yield items[at]; }
  for (const row of each(i)) {
    if (row) return keep(row) ? row : "refused";
    return "none";
  }
  return "empty";
}
function chosenVar<T, S extends T>(items: T[], i: number, first: T, c: boolean, keep: Keep<T, S>): S | string {
  const get = (at: number): T => { const got = c ? first : items[at]; return got; };
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
interface Box<V> { got: V }
function boxGiven<T, S extends T>(items: T[], i: number, box: Box<T>, keep: Keep<T, S>): S | string {
  const get = (at: number): T => { box.got = items[at]; return box.got; };
  const row = get(i);
  if (row) return keep(row) ? row : "refused";
  return "none";
}
function boxKept<T, S extends T>(box: Box<T>, keep: Keep<T, S>): S | string {
  const get = (): T => box.got;
  const row = get();
  if (row) return keep(row) ? row : "refused";
  return "none";
}
async function main(): Promise<void> {
  console.log(chosenVar(rows, 0, [7], false, two), chosenVar(rows, 5, [7], false, two));
  console.log(boxGiven(rows, 0, { got: [7] }, two), boxGiven(rows, 5, { got: [7] }, two), boxKept({ got: [1, 2] }, two));
  console.log(await awaited(rows, 0, two), await awaited(rows, 5, two));
  console.log(await awaitedOn(rows, 0, two), await awaitedOn(rows, 5, two));
  console.log(thrown(rows, 0, two), thrown(rows, 5, two));
}
main();

function* each<T>(items: T[]): Generator<T> { yield items[0]!; yield items[1]!; }
function toldEach<T>(items: T[]): string {
  let said = "";
  for (const item of each(items)) said += item === undefined ? "absent " : "there ";
  return said;
}
function toldEachAny<T>(items: T[]): string {
  let said = "";
  for (const item of each(items)) said += item === undefined ? "absent " : "there ";
  return said;
}
function toldSpread<T>(items: T[]): string {
  return [...each(items)].map((item) => (item === undefined ? "absent" : "there")).join();
}
function toldNext<T>(items: T[]): string {
  const step = each(items).next();
  return step.done ? "done" : step.value === undefined ? "absent" : "there";
}
function toldKept<T>(items: T[]): string {
  function* kept(): Generator<T> { const item = items[5]; yield item as T; }
  let said = "";
  for (const item of kept()) said += item === undefined ? "absent " : "there ";
  return said;
}
console.log(toldKept(["a"]), toldEach(["a"]), toldEachAny(["a"]), toldSpread(["a"]), toldNext([] as string[]));

class Last<T> {
  last: T;
  constructor(first: T) { this.last = first; }
  put(items: T[], at: number): void { this.last = items[at]!; }
  get(): T { return this.last; }
}
function outside<T>(items: T[], first: T): string {
  const box = new Last<T>(first);
  box.put(items, 5);
  return (box.last === undefined ? "absent" : "there") + " " + (box.get() === undefined ? "absent" : "there");
}
console.log(outside(["a"], "b"));
