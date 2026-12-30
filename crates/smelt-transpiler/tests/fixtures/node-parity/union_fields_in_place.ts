// A field of a union whose other arms were left aside.
type Who = { id: number; label: string };
type Paid = { kind: "paid"; amount: number; note: string; tags: string[]; who: Who; extra?: string };
type Free = { kind: "free"; why: string; tags: string[]; who: Who; extra?: string };
type Event = Paid | Free | { kind: "none" };

const owner: Who = { id: 1, label: "one" };
const paid: Event = { kind: "paid", amount: 4, note: "hi", tags: ["a"], who: owner };
const free: Event = { kind: "free", why: "gift", tags: [], who: owner, extra: "more" };

// A text, a number, a list and a record: the last two are the same ones.
function first(event: Event): string {
  if (event.kind === "none") return "none";
  const tags = event.tags;
  const who = event.who;
  tags.push("t" + event.tags.length);
  who.id += 1;
  const extra = event.extra ?? "nothing";
  if (event.kind === "paid") {
    const note = event.note;
    const amount = event.amount;
    return note + amount + tags.length + event.who.id + extra;
  }
  return event.why + event.tags.join("+") + event.who.label + extra;
}
console.log(first(paid), first(free), first(paid), first({ kind: "none" }));
console.log(owner, (paid as Paid).tags, (free as Free).tags);

// A field with another type in each arm.
type Lazy<T> =
  | { done: boolean; hasNext: false }
  | { done: boolean; hasNext: true; hasMany: false; next: T }
  | { done: boolean; hasNext: true; hasMany: true; next: T[] };
function take<T>(one: T, more: T[]): [boolean, T[]] {
  const out: T[] = [];
  let done = false;
  for (let i = 0; i < 3; i++) {
    let result: Lazy<T> = { done: false, hasNext: false };
    if (i === 1) result = { done: false, hasNext: true, hasMany: true, next: more };
    else if (i === 2) result = { done: true, hasNext: true, hasMany: false, next: one };
    if (result.hasNext) {
      if (result.hasMany) out.push(...result.next);
      else out.push(result.next);
    }
    done = done || result.done;
  }
  return [done, out];
}
console.log(take(3, [1, 2]), take("c", ["a", "b"]));

// The variable gets another value after the test, and the field is kept from before.
let current: Event = paid;
function replace(): string {
  current = { kind: "free", why: "later", tags: [], who: { id: 9, label: "nine" } };
  return "replaced";
}
function kept(): string {
  const event = current;
  if (event.kind !== "paid") return "not paid";
  const note = event.note;
  return replace() + note + event.amount + current.kind;
}
console.log(kept(), kept());

function local(start: Event, other: Event): string {
  let event = start;
  let text = "";
  for (let i = 0; i < 3; i++) {
    if (event.kind === "none") return text + "end";
    const who = event.who;
    event = i === 0 ? other : { kind: "none" };
    text += who.label + event.kind + " ";
  }
  return text;
}
console.log(local(paid, free), local(paid, { kind: "none" }));

// By `switch`, handed to a function, and thrown.
function told(event: Event): string {
  switch (event.kind) {
    case "paid":
      return event.note.toUpperCase() + [event.amount, event.who.label].join();
    case "free": {
      const { why, who } = event;
      return why + who.id;
    }
    default:
      throw new Error(event.kind);
  }
}
for (const event of [paid, free, { kind: "none" } as Event]) {
  try {
    console.log(told(event));
  } catch (error) {
    console.log("thrown", (error as Error).message);
  }
}

// A record, a function and a text: only the record has the field.
type Mixed = Who | ((n: number) => string) | string;
function label(value: Mixed): string {
  if (typeof value === "string") return value;
  if (typeof value === "function") return value(2);
  const text = value.label;
  value.label = text + "'";
  return text + value.label;
}
console.log(label("t"), label((n) => "f" + n), label(owner), owner.label);

// A list in each arm, of another type in one of them, written before and after it is
// read: by the arm that is left, and by the two that are.
interface Sold { kind: "sold"; items: string[] }
interface Sent { kind: "sent"; items: string[] }
interface Lost { kind: "lost"; items: number[] }
type Parcel = Sold | Sent | Lost;
function filled(parcel: Parcel): number {
  if (parcel.kind === "lost") {
    parcel.items.push(7);
    const counts = parcel.items;
    counts.push(counts.length);
    parcel.items.push(8);
    return counts.length + parcel.items.length;
  }
  parcel.items.push("p");
  const items = parcel.items;
  items.push("q" + items.length);
  parcel.items.push("r");
  return items.length * 10 + parcel.items.length;
}
const parcels: Parcel[] = [
  { kind: "sold", items: ["a", "b"] },
  { kind: "sent", items: ["c"] },
  { kind: "lost", items: [1, 2] },
];
for (const parcel of parcels) console.log(filled(parcel), parcel.items);

// The arms store unions of their own, and the read is all of them together.
interface Wide { kind: "wide"; both: string | number; some: string | number }
interface Slim { kind: "slim"; both: string; some: number | boolean }
interface Gone { kind: "gone" }
type Held = Wide | Slim | Gone;
function both(held: Wide | Slim): string | number {
  return held.both;
}
function some(held: Held): string {
  if (held.kind === "gone") return "gone";
  const found = held.some;
  if (typeof found === "string") return found.toUpperCase();
  return typeof found === "number" ? "#" + (found + 1) : String(!found);
}
const wide: Wide = { kind: "wide", both: 4, some: "x" };
const slim: Slim = { kind: "slim", both: "l", some: false };
console.log(both(wide), both(slim), both({ ...wide, both: "w" }));
console.log(some(wide), some(slim), some({ ...wide, some: 1 }), some({ ...slim, some: 2 }), some({ kind: "gone" }));
