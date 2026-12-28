type Run = () => number;
type Slot = Run | null;
type Wide = Run | null | undefined;

class Shelf<T> {
  all: T[];
  by: Map<string, T>;
  index: Record<string, T>;
  constructor(first: T, last: T) {
    this.all = [first, last];
    this.by = new Map([["a", first], ["b", last]]);
    this.index = { a: first, b: last };
  }
}
const one: Run = () => 1;
const two: Run = () => 2;
const text = (value: Wide): string => (value === undefined ? "undefined" : value === null ? "null" : `run ${value()}`);
const refuse = (n: number, at: string): void => {
  if (n < 0) throw new Error(at);
};

function plain(shelf: Shelf<Run>, n: number): void {
  try {
    console.log(text(shelf.all.find((x) => { refuse(n, "find"); return x === two; })));
    console.log(text(shelf.all.findLast((x) => { refuse(n, "findLast"); return x !== two; })));
    console.log(shelf.all.filter((x) => { refuse(n, "filter"); return x === one; }).map(text));
    console.log(shelf.all.reduce((a, b) => { refuse(n, "reduce"); return a === one ? b : a; })());
    console.log(text(shelf.all[0]), text(shelf.by.get("b")), text(shelf.by.get("z")), text(shelf.index["a"]));
    shelf.all.sort((a, b) => { refuse(n, "sort"); return b() - a(); });
    console.log(text(shelf.all.shift()), text(shelf.all.pop()), text(shelf.all.pop()));
  } catch (error) {
    console.log((error as Error).message);
  }
}

function nullable(shelf: Shelf<Slot>, n: number): void {
  try {
    console.log(text(shelf.all.find((x) => { refuse(n, "find"); return x === null; })));
    console.log(text(shelf.all.find((x) => x === one)), text(shelf.all.at(-1)), text(shelf.all.at(0)));
    console.log(shelf.all.map((x) => { refuse(n, "map"); return x; }).map(text));
    const [first, last] = shelf.all;
    console.log(text(first), text(last), first === shelf.index["a"], shelf.all.includes(last ?? null));
    console.log(text(shelf.by.get("a")), text(shelf.by.get("b")), text(shelf.by.get("z")));
    for (const [at, x] of shelf.all.entries()) console.log(at, text(x));
    console.log(text(shelf.all.shift()), text(shelf.all.pop()), text(shelf.all.pop()));
  } catch (error) {
    console.log((error as Error).message);
  }
}

function wide(shelf: Shelf<Wide>, n: number): void {
  try {
    console.log(text(shelf.all[0]), text(shelf.all[1]), shelf.all[0] === shelf.index["a"]);
    console.log(text(shelf.all.find((x) => { refuse(n, "find"); return x === null; })));
    console.log(shelf.all.map(text), text(shelf.by.get("a")), text(shelf.index["b"]));
    console.log(text(shelf.all.splice(0, 1)[0]), text(shelf.all.pop()), shelf.all.length);
  } catch (error) {
    console.log((error as Error).message);
  }
}

for (const n of [1, -1]) {
  plain(new Shelf<Run>(one, two), n);
  nullable(new Shelf<Slot>(null, two), n);
  wide(new Shelf<Wide>(undefined, null), n);
}

const lists = new Shelf<Run[]>([one], [two, one]);
console.log(lists.all.find((xs) => xs.length > 1)?.map((x) => x()), lists.by.get("a")?.[0]?.());
lists.all[0]?.push(two);
console.log(lists.index["a"]?.length, lists.all.filter((xs) => xs.length > 1).length);
