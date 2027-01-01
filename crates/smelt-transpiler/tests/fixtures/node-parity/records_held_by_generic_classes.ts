// A generic class that holds a generic record, seen at wider type arguments.
interface Box<V> { value: V }
interface Page<V> { boxes: Box<V>[]; top?: Box<V> }
interface Lens<V> { own: V; map(x: V): V; each?(x: V[]): void }

class Holder<V> {
  value: V;
  constructor(value: V) { this.value = value; }
}

// What its functions give: a record, a list, a list of records and its own kind.
interface Giver<V> {
  own: V;
  box: () => Box<V>;
  maybe: () => Box<V> | undefined;
  list: () => V[];
  some: () => V[] | undefined;
  held: () => Holder<V>;
  boxes: () => Box<V>[];
  next?: () => Giver<V>;
}

class Store<V> {
  page?: Page<V>;
  lens?: Lens<V>;
  giver?: Giver<V>;
}

// Each is the object the function gives, and not a copy of it.
function give(store: Store<unknown>): void {
  const giver = store.giver!;
  giver.box().value = "box";
  giver.maybe()!.value = "maybe";
  giver.list().push("list");
  giver.some()!.push("some");
  giver.held().value = "held";
  console.log(giver.held() === giver.held());
  giver.boxes()[0]!.value = "item";
  giver.boxes().push({ value: "pushed" });
  const next = giver.next!();
  next.own = "next";
  next.next!().own = "last";
  console.log(giver.box() === giver.box(), giver.list() === giver.list(), next === giver.next!());
}

function makeGiver(own: string, next?: () => Giver<string>): Giver<string> {
  const box: Box<string> = { value: own };
  const maybe: Box<string> = { value: own };
  const list = [own];
  const some = [own];
  const held = new Holder(own);
  const boxes: Box<string>[] = [{ value: own }];
  return { own, box: () => box, maybe: () => maybe, list: () => list, some: () => some, held: () => held, boxes: () => boxes, next };
}

// The record's functions take and give the values of the class's own type.
function through(store: Store<unknown>): void {
  const lens = store.lens!;
  console.log(String(lens.own), String(lens.map("q")));
  lens.each?.(["y", "z"]);
  lens.own = "n";
}

// A list of records beside them: the class still compiles, and every read is right.
function read(store: Store<unknown>): void {
  const page = store.page!;
  console.log(page.boxes.length, String(page.boxes[0]!.value), String(page.top?.value));
}

const given: string[] = [];
const lens: Lens<string> = {
  own: "a",
  map: (x: string) => x + "!",
  each: (x: string[]) => { given.push(...x); },
};
const store = new Store<string>();
store.lens = lens;
store.page = { boxes: [{ value: "first" }, { value: "second" }], top: { value: "top" } };
through(store);
read(store);
console.log(lens.own, given.join(), store.lens === lens, lens.map("w"));

const last = makeGiver("c");
const middle = makeGiver("b", () => last);
const giver = makeGiver("a", () => middle);
store.giver = giver;
give(store);
console.log(giver.box().value, giver.maybe()!.value, giver.list().join(), JSON.stringify(giver.boxes()));
console.log(giver.some()!.join(), giver.held().value);
console.log(giver.own, middle.own, last.own, store.giver === giver);

// The same without a class: a record that a function gives, here through another one.
interface Maker<V> { own: V; deep: () => () => Box<V> }

function make(maker: Maker<unknown>): void {
  maker.own = "made";
  maker.deep()().value = "deep";
}

const inner: Box<string> = { value: "a" };
const maker: Maker<string> = { own: "a", deep: () => () => inner };
make(maker);
console.log(maker.own, inner.value, maker.deep()() === inner);

// Nothing but the view writes the record, and it writes another type.
interface Reader<V> { get: () => Box<V>; count: number }

function put(reader: Reader<unknown>): void {
  reader.get().value = 5;
  reader.count += 1;
}

const kept: Box<string> = { value: "a" };
const reader: Reader<string> = { get: () => kept, count: 1 };
put(reader);
const found: unknown = kept.value;
console.log(typeof found, reader.count);
