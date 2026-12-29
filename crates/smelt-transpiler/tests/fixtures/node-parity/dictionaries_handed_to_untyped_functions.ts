// A dictionary handed to a function known only at run time is the object the
// caller holds: what the function writes, the caller reads, and the other way.

type Handler<F> = { on: F };

// Text keys, text values.
type OnTexts = (slots: Record<string, string>) => void;
function fillTexts(handler: Handler<OnTexts>, slots: Record<string, string>): void {
  handler.on(slots);
}
const texts: Record<string, string> = { x: "one" };
fillTexts(
  {
    on: (all) => {
      all.y = "two";
      all.x = "new";
    },
  },
  texts,
);
console.log(JSON.stringify(texts));

// Text keys, number values; a key the function deletes is gone.
type OnCounts = (counts: Record<string, number>) => void;
function count(handler: Handler<OnCounts>, counts: Record<string, number>): number {
  handler.on(counts);
  return counts["total"] ?? -1;
}
const counts: Record<string, number> = { a: 1, b: 2 };
console.log(
  count(
    {
      on: (all) => {
        let total = 0;
        for (const key of Object.keys(all)) total += all[key]!;
        all["total"] = total;
        delete all["a"];
      },
    },
    counts,
  ),
  JSON.stringify(counts),
);

// Number keys.
type OnNames = (names: Record<number, string>) => void;
function name(handler: Handler<OnNames>, names: Record<number, string>): void {
  handler.on(names);
}
const names: Record<number, string> = { 2: "two" };
name(
  {
    on: (all) => {
      all[1] = "one";
      all[2] = all[2] + "!";
    },
  },
  names,
);
console.log(JSON.stringify(names), names[1], Object.keys(names).length);

type OnSquares = (squares: Record<number, number>) => void;
function square(handler: Handler<OnSquares>, squares: Record<number, number>): void {
  handler.on(squares);
}
const squares: Record<number, number> = {};
square(
  {
    on: (all) => {
      for (let index = 1; index <= 3; index++) all[index] = index * index;
    },
  },
  squares,
);
console.log(JSON.stringify(squares), squares[3]);

// A dictionary that can be absent.
type OnMaybe = (slots: Record<string, string> | undefined, more: Record<string, number> | null) => void;
function maybe(
  handler: Handler<OnMaybe>,
  slots: Record<string, string> | undefined,
  more: Record<string, number> | null,
): void {
  handler.on(slots, more);
}
const mark: Handler<OnMaybe> = {
  on: (slots, more) => {
    if (slots) slots.seen = "yes";
    if (more !== null) more.seen = 1;
    console.log(slots === undefined, more === null);
  },
};
const given: Record<string, string> = {};
const more: Record<string, number> = {};
maybe(mark, given, null);
maybe(mark, undefined, more);
console.log(JSON.stringify(given), JSON.stringify(more));

// Inside a list, and inside a record.
type OnRows = (rows: Record<string, number>[]) => void;
function rowsOf(handler: Handler<OnRows>, rows: Record<string, number>[]): void {
  handler.on(rows);
}
const first: Record<string, number> = { n: 1 };
const rows = [first];
rowsOf(
  {
    on: (all) => {
      all[0]!.n = 10;
      all.push({ n: 2 });
    },
  },
  rows,
);
console.log(JSON.stringify(rows), first.n);

interface Page {
  title: string;
  slots: Record<string, string>;
}
type OnPage = (page: Page) => void;
function render(handler: Handler<OnPage>, page: Page): void {
  handler.on(page);
}
const page: Page = { title: "home", slots: { head: "h" } };
const heldSlots = page.slots;
render(
  {
    on: (all) => {
      all.slots.foot = all.title;
    },
  },
  page,
);
console.log(JSON.stringify(page), JSON.stringify(heldSlots));

// Kept by the function, and written by both sides later.
class Keeper {
  kept: Record<string, string> = {};
  write(): void {
    this.kept.late = "kept";
  }
}
const keeper = new Keeper();
const shared: Record<string, string> = { x: "one" };
fillTexts(
  {
    on: (all) => {
      keeper.kept = all;
    },
  },
  shared,
);
keeper.write();
shared.after = "caller";
console.log(JSON.stringify(shared), JSON.stringify(keeper.kept), keeper.kept === shared);

// Only read.
type OnRead = (counts: Record<string, number>) => number;
function total(handler: Handler<OnRead>, counts: Record<string, number>): number {
  return handler.on(counts);
}
console.log(
  total({ on: (all) => Object.values(all).reduce((sum, value) => sum + value, 0) }, { a: 1, b: 2 }),
);


// A record held as a dictionary.
type Prices = { apple: number; pear: number };
type OnPrices = (prices: Record<string, number>) => void;
function reprice(handler: Handler<OnPrices>, prices: Record<string, number>): void {
  handler.on(prices);
}
const prices: Prices = { apple: 1, pear: 2 };
reprice({ on: (all) => { all.apple = 5; } }, prices);
console.log(JSON.stringify(prices), prices.apple);

// Values that are records, lists and dictionaries.
interface User { name: string }
type OnUsers = (users: Record<string, User>) => void;
function users(handler: Handler<OnUsers>, all: Record<string, User>): void { handler.on(all); }
const people: Record<string, User> = { a: { name: "Ann" } };
users({ on: (all) => { all.b = { name: "Bob" }; all.a!.name = "Anna"; } }, people);
console.log(JSON.stringify(people));

type OnLists = (lists: Record<string, string[]>) => void;
function lists(handler: Handler<OnLists>, all: Record<string, string[]>): void { handler.on(all); }
const groups: Record<string, string[]> = { a: ["1"] };
lists({ on: (all) => { all.a!.push("2"); all.b = ["3"]; } }, groups);
console.log(JSON.stringify(groups));

type OnNested = (nested: Record<string, Record<string, number>>) => void;
function nested(handler: Handler<OnNested>, all: Record<string, Record<string, number>>): void { handler.on(all); }
const deep: Record<string, Record<string, number>> = { a: { n: 1 } };
nested({ on: (all) => { all.a!.n = 2; all.b = { m: 3 }; } }, deep);
console.log(JSON.stringify(deep));

// Literal keys.
type OnSides = (sides: Record<"left" | "right", number>) => void;
function sides(handler: Handler<OnSides>, all: Record<"left" | "right", number>): void { handler.on(all); }
const box: Record<"left" | "right", number> = { left: 1, right: 2 };
sides({ on: (all) => { all.left = 9; } }, box);
console.log(JSON.stringify(box));

// Several functions, called in turn; a generic class that holds one.
type Step = (state: Record<string, number>) => void;
class Runner<F> {
  steps: F[] = [];
  add(step: F): void { this.steps.push(step); }
}
function run(runner: Runner<Step>, state: Record<string, number>): void {
  for (const step of runner.steps) step(state);
}
const runner = new Runner<Step>();
runner.add((state) => { state.n = (state.n ?? 0) + 1; });
runner.add((state) => { state.n = (state.n ?? 0) * 10; });
const state: Record<string, number> = { n: 1 };
run(runner, state);
console.log(JSON.stringify(state));

// Untyped callbacks.
const loose: any = { on: (all: Record<string, string>) => { all.k = "v"; } };
const target: Record<string, string> = {};
loose.on(target);
const typed: (all: Record<string, string>) => void = loose.on;
const second: Record<string, string> = {};
typed(second);
console.log(JSON.stringify(target), JSON.stringify(second));

// A function that takes a function that takes a dictionary.
type Outer = (inner: (all: Record<string, string>) => void) => void;
function outer(handler: Handler<Outer>, log: Record<string, string>): void {
  handler.on((all) => { all.inner = "wrote"; Object.assign(log, all); });
}
const seen: Record<string, string> = {};
const own: Record<string, string> = { own: "1" };
outer({ on: (inner) => { inner(own); } }, seen);
console.log(JSON.stringify(own), JSON.stringify(seen));
