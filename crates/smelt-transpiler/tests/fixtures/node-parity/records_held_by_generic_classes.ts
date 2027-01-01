// A generic class that holds a generic record, seen at wider type arguments.
interface Box<V> { value: V }
interface Page<V> { boxes: Box<V>[]; top?: Box<V> }
interface Lens<V> { own: V; map(x: V): V; each?(x: V[]): void }

class Store<V> {
  page?: Page<V>;
  lens?: Lens<V>;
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
