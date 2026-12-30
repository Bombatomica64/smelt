"use strict";
// A call that names a receiver enters a frame that does not read `this`; that frame,
// or one further down, calls a function that does, and names no receiver. The reader
// finds `undefined`, never the receiver of the earlier call. `seen` is that reader;
// every line calls through `host`, whose name must not show unless a call names it.

type Reader = (this: any) => string;

const seen: Reader = function (this: any): string {
  return this === undefined ? "none" : String(this.name);
};

// Called by name only: each relies on its caller for an empty channel.
function plain(run: () => string): string {
  return run();
}
function twice(run: () => string): string {
  return plain(run) + "," + plain(run);
}
function each(items: number[], run: (item: number) => string): string {
  return items.map(run).join(",");
}
function nested(rows: number[][], run: (item: number) => string): string {
  return rows.map(row => row.filter(item => run(item) === "none").length).join(",");
}
function sorted(items: number[], run: () => string): string {
  const order: string[] = [];
  [...items].sort((left, right) => {
    order.push(run());
    return left - right;
  });
  return order.every(text => text === "none") ? "none" : "a receiver";
}
function through(depth: number, run: () => string): string {
  return depth === 0 ? run() : through(depth - 1, run);
}

function fails(): string {
  throw new Error("stop");
}

const record: { run: Reader; list: Reader[] } = { run: seen, list: [seen, seen] };
const union: Reader | string = Math.random() < 2 ? seen : "text";
const erased: any = seen;

const host: any = {
  name: "host",
  seen,
  byName() {
    return plain(seen as () => string) + "/" + twice(seen as () => string);
  },
  deep() {
    return through(3, seen as () => string);
  },
  inOperations() {
    return each([1, 2], seen) + "/" + nested([[1, 2], [3]], seen) + "/" + sorted([3, 1, 2], seen as () => string);
  },
  fromPlaces() {
    const run = record.run;
    const [first] = record.list;
    const text = typeof union === "string" ? union : union();
    return [run(), first!(), text, erased()].join(",");
  },
  asMembers() {
    return record.run() === seen.call(record) ? "the record" : "another";
  },
  caught() {
    let text = "";
    try {
      text = plain(fails);
    } catch {
      text = "caught";
    }
    return text + "," + plain(seen as () => string);
  },
  // An arrow here has the method's own `this`, and still hands none on.
  arrow() {
    const own = (): string => String(this.name) + "+" + plain(seen as () => string);
    return own() + "/" + [1].map(own).join();
  },
};

console.log("member", host.seen());
console.log("by name", host.byName());
console.log("deep", host.deep());
console.log("in operations", host.inOperations());
console.log("from places", host.fromPlaces());
console.log("as members", host.asMembers());
console.log("caught", host.caught());
console.log("arrow", host.arrow());

// Function items and closures that are values too: a call can name a receiver for
// them, and then they clear it.
const table: any = { name: "table", plain, twice, each, through };
console.log("items", table.plain(seen), table.twice(seen), table.each([1], seen), table.through(2, seen));

function makes(run: Reader): any {
  const own = (): string => run();
  const kept = (): string => plain(run as () => string);
  return { name: "made", own, kept, plainly: own() };
}
const made = makes(seen);
console.log("closures", made.plainly, made.own(), made.kept());

// A callback a function keeps, and the same one handed to an operation.
const waiting: any = { name: "waiting", list: [] as Array<() => string> };
function keeps(run: () => string): string {
  waiting.list.push(run);
  return [0].map(run).join();
}
console.log("kept", keeps(() => plain(seen as () => string)), waiting.list[0]());

// `call`, `apply` and `bind` name one, for that call only.
const relay = function (this: any, run: Reader): string {
  return plain(run as () => string) + "+" + String(this.name) + "+" + run.call(this);
};
const relayed = function (run: Reader): string {
  return plain(run as () => string) + "+" + run.apply({ name: "given" }, []) + "+" + run();
};
console.log("call", relay.call({ name: "first" }, seen), relayed.call({ name: "first" }, seen));
console.log("apply", relay.apply({ name: "second" }, [seen]), relayed.apply({ name: "second" }, [seen]));
console.log("bind", relay.bind({ name: "third" })(seen), relayed.bind({ name: "third" })(seen));
const bound = seen.bind({ name: "bound" });
console.log("bound callback", table.plain(bound), table.each([1, 2], bound), plain(seen as () => string));

// A frame that hands its own receiver on, and one that does not, in turn.
function hands(this: any, run: Reader): string {
  return run.apply(this, []) + "+" + plain(run as () => string) + "+" + run.apply(this, []);
}
console.log("handed on", hands.call({ name: "owner" }, seen), table.plain(() => hands.call({ name: "inner" }, seen)));

// A throw leaves nothing behind.
const throwing: any = {
  name: "throwing",
  run(run: Reader): string {
    run.call(this);
    throw new Error(plain(run as () => string));
  },
};
for (const turn of [1, 2]) {
  try {
    throwing.run(seen);
  } catch (error) {
    console.log("thrown", turn, (error as Error).message, plain(seen as () => string));
  }
}

// A generator runs after the call that made it is over.
const lazy: any = {
  name: "lazy",
  *walk(run: Reader): Generator<string> {
    yield plain(run as () => string);
    yield* [1, 2].map(() => run());
    yield run.call(this);
    yield plain(run as () => string);
  },
};
console.log("generator", [...lazy.walk(seen)].join(","));
const stepped: any = { name: "stepped", next: (steps: Iterator<string>) => steps.next().value + "," + plain(seen as () => string) };
console.log("stepped", stepped.next(lazy.walk(seen)));

class Box {
  name = "box";
  constructor(public run: Reader) {}
  show(): string {
    const run = this.run;
    return plain(run as () => string) + "+" + this.run() + "+" + run();
  }
  get shown(): string {
    return plain(this.run as () => string);
  }
  static of(run: Reader): string {
    return plain(run as () => string);
  }
}
const box = new Box(seen);
const boxed: any = box;
console.log("class", box.show(), box.shown, Box.of(seen), boxed.show(), boxed.shown);

// Calls the language makes itself name the object they find the function in.
const called: any = {
  name: "called",
  get shown() {
    return plain(seen as () => string);
  },
  set shown(text: string) {
    console.log("setter", text, plain(seen as () => string));
  },
  toString() {
    return plain(seen as () => string);
  },
  toJSON() {
    return plain(seen as () => string);
  },
};
called.shown = "new";
console.log("getter", called.shown, "text", `${called}`, "json", JSON.stringify(called));
const Made: any = function (this: any) {
  this.name = "instance";
  this.found = plain(seen as () => string) + "," + seen.call(this);
};
console.log("constructed", new Made().found);
const listed: any = [1, 2];
listed.name = "listed";
console.log("untyped list", listed.map(() => plain(seen as () => string)).join(","), listed.map(seen).join(","));

async function later(run: Reader): Promise<string> {
  const before = plain(run as () => string);
  await null;
  return before + "," + plain(run as () => string) + "," + run();
}
const waits: any = {
  name: "waits",
  later,
  async own(run: Reader): Promise<string> {
    const before = plain(run as () => string);
    await null;
    return before + "," + run.call(this) + "," + plain(run as () => string);
  },
};
const flow: any = {
  name: "flow",
  async *walk(run: Reader): AsyncGenerator<string> {
    yield plain(run as () => string);
    await null;
    yield plain(run as () => string) + "," + run() + "," + run.call(this);
  },
};
async function main(): Promise<void> {
  const steps: any = flow.walk(seen);
  console.log("async generator", (await steps.next()).value, (await steps.next()).value);
  console.log("async", await waits.later(seen));
  console.log("async method", await waits.own(seen));
  const both: string[] = await Promise.all([waits.own(seen) as Promise<string>, later(seen), waits.later(seen) as Promise<string>]);
  console.log("both", both.join(" "));
  const settled = await Promise.resolve(1).then(() => plain(seen as () => string));
  console.log("then", settled);
}
void main();
