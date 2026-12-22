// `console.log` of generic classes, interfaces and unions draws their fields as Node does,
// the absent value of a nullable type argument included.
class Cell<T> {
  held: T;
  constructor(held: T) { this.held = held; }
  get(): T { return this.held; }
}
class Pair<A, B> { constructor(public first: A, public second: B) {} }
class Named<T> extends Cell<T> {
  name: string;
  constructor(name: string, held: T) { super(held); this.name = name; }
}
class Chain<T> {
  next: Chain<T> | null = null;
  constructor(public value: T) {}
}
class Many<T> {
  items: T[] = [];
  byName: Record<string, T> = {};
  last: T | undefined = undefined;
  add(name: string, item: T): void {
    this.items.push(item);
    this.byName[name] = item;
    this.last = item;
  }
}
class Either<T> { constructor(public value: T | number) {} }
class Tagged<T> { count = 0; constructor(public tag: string) {} bump(_: T): void { this.count += 1; } }
interface Entry<V> { key: string; value: V; note?: V }

function absent(): number | null { return null; }
function present(): number | null { return 2; }
function missing(): number | undefined { return undefined; }

console.log(new Cell(absent()));
console.log(new Cell(missing()));
console.log(new Cell(3), new Cell("s"), new Cell(true));
console.log(new Pair(1, "b"));
console.log(new Pair(absent(), missing()));
console.log([new Cell(1), new Cell(2)]);
console.log([new Cell(absent())]);
console.log({ c: new Cell(true) });
console.log(new Map([["k", new Cell(absent())]]));
console.log(new Cell(new Cell(absent())));
console.log(new Cell([absent(), 1]));
console.log(new Named("n", absent()));
const chain = new Chain(absent());
chain.next = new Chain(present());
console.log(chain);
const many = new Many<number | null>();
console.log(many);
many.add("a", null);
many.add("b", 4);
console.log(many);
const words = new Many<string>();
words.add("a", "x");
console.log(words);
console.log(new Either<string>("s"), new Either<string>(4));
const tagged = new Tagged<string>("t");
tagged.bump("x");
console.log(tagged);
const entry: Entry<number | null> = { key: "k", value: null };
console.log(entry);
const noted: Entry<number | null> = { key: "k", value: 1, note: null };
console.log(noted);
const maybe: Cell<string> | null = Math.random() < 2 ? new Cell("in") : null;
console.log(maybe);

interface Some<T> { kind: "some"; value: T }
interface None { kind: "none" }
type Opt<T> = Some<T> | None;
class Holder<T> { constructor(public item: Opt<T>, public list: Opt<T>[]) {} }
function some<T>(value: T): Opt<T> { return { kind: "some", value }; }
function none<T>(): Opt<T> { return { kind: "none" }; }
function hold<T>(value: T): Holder<T> { return new Holder(some(value), [some(value), none<T>()]); }
console.log(some(1), some("a"));
console.log(some(absent()));
console.log(hold(1));
console.log(hold(absent()));
console.log([hold("s")]);

function show<T>(value: T): void {
  console.log(new Cell(value));
  console.log([new Cell(value)]);
  console.log(new Pair(value, [value]));
}
show(1);
show("a");
show([1, 2]);
show({ a: 1 });
