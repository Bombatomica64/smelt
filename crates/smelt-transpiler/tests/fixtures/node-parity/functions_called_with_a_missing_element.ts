// A function made here may be called with an element that is not there, whatever
// holds it: a variable, a record, a list, a function it is handed on through.
interface Asks<T> {
  ask?: (item: T) => string;
  name: string;
}
interface Swap<A, B> {
  take?: (item: A) => void;
  held: B;
  other: Swap<B, A> | null;
}
class Named<T> {
  convert?: (item: T) => string;
  name = "named";
}
class Holding<T> extends Named<T> {
  item: T;
  constructor(item: T) {
    super();
    this.item = item;
  }
}
function call<T>(items: T[], at: number, ask: (item: T) => string): string {
  const item = items[at];
  return ask(item);
}
function through<T>(items: T[], ask: (item: T) => string): string {
  return call(items, items.length, ask);
}
function inRecord<T>(items: T[], asks: Asks<T>): string {
  const item = items[items.length];
  return asks.ask ? asks.ask(item) : asks.name;
}
function later<T>(items: T[], ask: (item: T) => string): () => string {
  return () => {
    const item = items[items.length];
    return ask(item);
  };
}
function each<T>(items: T[], ask: (item: T) => boolean): boolean {
  const item = items[items.length];
  return ask(item);
}
function looped<T>(items: T[], ask: (item: T) => string): string {
  let said = "";
  for (let at = 0; at <= items.length; at++) {
    const item = items[at];
    said += ask(item)[0];
  }
  return said;
}
function taken<T>(items: T[], ask: (item: T) => string): string {
  const [, second] = items;
  return ask(second);
}
function counted<T>(items: T[], ask: (item: T) => string): string {
  const item = items.at(-3)!;
  return items.length < 3 ? "short" : ask(item);
}
function absent<T>(items: T[]): boolean {
  return each(items, (item) => item === undefined);
}
function ways<T>(items: T[]): string {
  const say = (item: T): string => (item === undefined ? "absent" : "there");
  return [looped(items, say), taken(items, say), counted(items, say)].join();
}
function written<T>(items: T[]): string {
  return `${items[items.length]}`;
}
function cast<T, U>(items: T[], other: U): string {
  const item = items[items.length];
  const taken = item as unknown as U;
  const same = [other].map(() => taken);
  return same[0] === undefined ? "absent" : "there";
}
function narrowed<T, U extends T>(items: T[], other: U): string {
  const item = items[items.length];
  const taken = item as U;
  return taken === undefined ? "absent" : other === undefined ? "none" : "there";
}
function stored<T>(items: T[]): string {
  const say = (item: T): string => (item === undefined ? "absent" : "there");
  const held = { say, count: items.length };
  const item = items[held.count];
  return held.say(item);
}
function direct<T>(items: T[]): string {
  return call(items, 9, (item) => (item === undefined ? "absent" : "there"));
}
function twice<T>(items: T[]): string {
  return through(items, (item) => (item === undefined ? "absent" : "there"));
}
function record<T>(items: T[]): string {
  const asks: Asks<T> = { ask: (item) => (item === undefined ? "absent" : "there"), name: "n" };
  return inRecord(items, asks);
}
function assigned<T>(items: T[]): string {
  const asks: Asks<T> = { name: "n" };
  asks.ask = (item) => (item === undefined ? "absent" : "there");
  return inRecord(items, asks);
}
function listed<T>(items: T[]): string {
  const list = [(item: T): string => (item === undefined ? "absent" : "there")];
  return list.map((ask) => call(items, items.length, ask)).join();
}
function delayed<T>(items: T[]): string {
  return later(items, (item) => (item === undefined ? "absent" : "there"))();
}
function swapped<T>(items: T[]): string {
  const item = items[items.length];
  const swap: Swap<T, number> = { held: 0, other: { held: item, other: null } };
  const other = swap.other;
  if (other === null) return "none";
  const held = other.held;
  return held === undefined ? "absent" : "there";
}
function inherited<T>(items: T[]): string {
  const item = items[items.length];
  const named: Named<T> = new Holding(item);
  const holding = named as Holding<T>;
  return holding.item === undefined ? "absent" : "there";
}
function present<T>(items: T[]): string {
  return items.map((item) => (item === undefined ? "absent" : "there")).join();
}
function widened<T, U extends T>(items: U[], other: T, own: boolean): T {
  const read: U = items[items.length];
  const taken: T = read;
  return own ? other : taken;
}
function widens<V, W extends V>(items: W[], other: V): string {
  const got: V = widened<V, W>(items, other, false);
  return got === undefined ? "absent" : "there";
}
console.log(direct([1]), direct(["a"]), twice([1]), twice([true]));
console.log(record([1]), record(["a"]), assigned([1]), assigned(["a"]), listed([1]), listed(["a"]));
console.log(delayed([1]), delayed(["a"]), swapped([1]), swapped(["a"]), inherited([1]), inherited(["a"]));
console.log(present([1, 2]), present(["a"]), inRecord([1], { name: "only" }));
console.log(absent([1]), absent(["a"]), ways([1]), ways(["a"]), ways(["a", "b", "c"]), stored([1]), stored(["a"]));
console.log(written([1]), written(["a"]), written([true]));
console.log(cast(["a"], "b"), cast([1], 2), narrowed<string, string>(["a"], "b"));
console.log(widens(["a"], "b"), widens([1], 2));
