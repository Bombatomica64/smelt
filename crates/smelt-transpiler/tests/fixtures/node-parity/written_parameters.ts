// What a function writes into a value it is given, the caller sees, however many
// calls away the write is.
type User = { name: string; tags: string[]; visits: number };

function rename(user: User, name: string): void {
  user.name = name;
  user.visits += 1;
}
function welcome(user: User): string {
  rename(user, user.name + "!");
  return "hello " + user.name;
}
function greet(user: User): string {
  const same = user;
  return welcome(same) + ", " + welcome(same);
}
const ann: User = { name: "Ann", tags: [], visits: 0 };
const saved = ann.name;
console.log(greet(ann));
console.log(saved, ann.name, ann.visits);

// A function that gives its parameter another value writes into that one.
function replaced(user: User): string {
  user = { name: "other", tags: [], visits: 9 };
  rename(user, "changed");
  return user.name;
}
console.log(replaced(ann), ann.name, ann.visits);

// Two functions that call each other.
function even(row: { n: number }, left: number): void {
  if (left > 0) odd(row, left - 1);
}
function odd(row: { n: number }, left: number): void {
  row.n += 1;
  if (left > 0) even(row, left - 1);
}
const counted = { n: 0 };
even(counted, 5);
console.log(counted.n);

// Written by a callback.
function each(users: User[], change: (user: User) => void): void {
  for (const user of users) change(user);
}
function once(user: User, change: (user: User) => void): string {
  change(user);
  return user.name;
}
const bob: User = { name: "Bob", tags: [], visits: 0 };
console.log(once(bob, (user) => { user.name = "Rob"; user.tags.push("renamed"); }));
console.log(bob.name, bob.tags.join(), bob.visits);
each([ann, bob], (user) => rename(user, user.name.toUpperCase()));
console.log(ann.name, bob.name, ann.visits, bob.visits);
function listed(items: number[], change: (items: number[]) => void): number {
  change(items);
  return items.length;
}
const some = [1, 2];
console.log(listed(some, (items) => { items.push(3); }), some.join());

// Written in an operation that can throw.
function sorted(items: number[]): string {
  try {
    items.sort((a, b) => {
      if (a === 13 || b === 13) throw new Error("thirteen");
      return a - b;
    });
    return "sorted";
  } catch (error) {
    return (error as Error).message;
  }
}
const numbers = [3, 1, 2];
console.log(sorted(numbers), numbers.join());
console.log(sorted([13, 1]));
function twice(items: number[]): string {
  return sorted(items) + " " + items[0];
}
const more = [9, 8, 7];
console.log(twice(more), more.join());
function filled(counts: Record<string, number>, text: string): string {
  try {
    Object.assign(counts, JSON.parse(text));
    return "read";
  } catch {
    return "not read";
  }
}
const counts: Record<string, number> = { a: 1 };
console.log(filled(counts, '{"b": 2}'), JSON.stringify(counts));
console.log(filled(counts, "{"), JSON.stringify(counts));
function added(seen: Map<string, number>, tags: Set<string>, key: string): void {
  try {
    seen.set(key, JSON.parse(key).length);
    tags.add(key);
  } catch {
    tags.add("bad " + key);
  }
}
const seen = new Map<string, number>();
const tags = new Set<string>();
added(seen, tags, "[1, 2]");
added(seen, tags, "[");
console.log(seen.size, seen.get("[1, 2]"), [...tags].join("|"));
function dropped(users: User[]): string {
  try {
    const last = users.pop();
    if (!last) throw new Error("empty");
    last.name = "gone";
    return last.name;
  } catch (error) {
    return (error as Error).message;
  }
}
const users = [ann, bob];
console.log(dropped(users), dropped(users), dropped(users), users.length, ann.name, bob.name);

// A plain dictionary, whose entries are numbers under number keys.
function merged(slots: Record<number, string>, extra: Record<number, string>): void {
  Object.assign(slots, extra);
}
function mergedLater(slots: Record<number, string>, extra: Record<number, string>): void {
  merged(slots, extra);
}
const slots: Record<number, string> = { 1: "one" };
mergedLater(slots, { 2: "two" });
console.log(slots[1], slots[2], Object.keys(slots).length);

// Nowhere else than in what can throw, and seen two calls away.
function noted(tags: Set<string>, text: string): string {
  try {
    tags.add(JSON.parse(text));
    return "noted";
  } catch {
    return "refused";
  }
}
function notedTwice(tags: Set<string>, text: string): string {
  return noted(tags, text) + " " + noted(tags, text + "]") + " " + tags.size;
}
const notes = new Set<string>(["first"]);
console.log(notedTwice(notes, '"second"'), [...notes].join());
function shortened(rows: User[], keep: (user: User) => boolean): number {
  try {
    rows.splice(0, rows.findIndex(keep));
    rows.reverse();
    rows.sort((a, b) => a.visits - b.visits);
  } catch {
    return -1;
  }
  return rows.length;
}
const rows: User[] = [1, 5, 4].map((visits) => ({ name: "u" + visits, tags: [], visits }));
console.log(shortened(rows, (user) => user.visits > 1), rows.map((user) => user.name).join());
