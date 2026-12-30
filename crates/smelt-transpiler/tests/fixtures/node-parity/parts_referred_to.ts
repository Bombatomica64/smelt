type Address = { street: string; tags: string[] };
type User = { name: string; mail: string; home: Address; pair: [string, string] };

function user(n: number): User {
  return {
    name: "name" + n,
    mail: "mail" + n,
    home: { street: "street" + n, tags: ["a" + n, "b" + n] },
    pair: ["left" + n, "right" + n],
  };
}
const kept: User[] = [];
function keep(u: User): number { kept.push(u); return kept.length; }
function keepText(t: string, into: string[]): number { into.push(t); return into.length; }
function show(...xs: unknown[]): void { console.log(xs.join("|")); }

// A field looked at while the ones beside it are handed on.
function beside(u: User): string {
  const name = u.name;
  const out: string[] = [];
  keepText(u.mail, out);
  keepText(u.home.street, out);
  return name + name.length + out.join(",") + name;
}
// The whole is handed on while a field of it is still used.
function wholeGoes(u: User): string {
  const name = u.name;
  const street = u.home.street;
  const n = keep(u);
  return name + street + n;
}
// A field of a field, through a name for the inner record.
function through(u: User): string {
  const home = u.home;
  const street = home.street;
  const tags = home.tags;
  const n = keep(u);
  return street + tags.length + tags[1] + n + home.street;
}
// The variable gets another value while the old one's field is used.
function rebound(a: User, b: User): string {
  let cur = a;
  let before = cur.name;
  const all: string[] = [];
  for (let i = 0; i < 3; i++) {
    all.push(before + ">" + cur.name);
    before = cur.name;
    cur = i % 2 === 0 ? b : user(i + 10);
  }
  return all.join(",") + before + cur.name;
}
// One of two, then both variables go.
function either(a: User, b: User, first: boolean): string {
  const home = first ? a.home : b.home;
  let name: string;
  if (first) { name = a.name; } else { name = b.name; }
  const seen = home.street + name;
  const n = keep(a) + keep(b);
  return seen + n + name + home.tags.join("");
}
// Items of a pair, in a loop over pairs.
function pairs(entries: [string, User][]): string {
  let out = "";
  for (const [key, value] of entries) {
    const { name, home: { street, tags } } = value;
    if (name === "name2") { out += "skip;"; continue; }
    out += key + name + street + tags.join("+") + ";";
    if (key === "k1") entries.push(["late", value]);
    if (out.length > 200) break;
  }
  return out;
}
// The list a record is in is written while a field of the record is used.
function written(users: User[]): string {
  const first = users[0];
  const name = first.name;
  const tags = first.home.tags;
  users.unshift(user(50));
  users[1] = user(51);
  tags.push("more");
  return name + tags.join(",") + users[0].name + users[1].name + first.mail;
}
// The field is the last use of what was read out of the list, which is written next.
function givenBack(users: User[]): string {
  let out = "";
  for (let i = 0; i < 2; i++) {
    const u = users[i];
    const name = u.name;
    const { street, tags } = u.home;
    out += name + street;
    out += tags[0] + name + ";";
    users.push(user(60 + i));
  }
  return out + users.length;
}
// One of two values on one way, and the variable it came from gets another.
function oneWay(a: User, b: User, first: boolean): string {
  let w = b;
  let name = a.name;
  if (first) name = w.name;
  w = user(70);
  return name + name.length + w.name + a.name + b.name;
}
// Four records down.
type Deep = { a: { b: { c: { d: { left: string; right: string } } } } };
function deep(x: Deep, into: string[]): string {
  const left = x.a.b.c.d.left;
  keepText(x.a.b.c.d.right, into);
  const all = x.a.b;
  keepText(all.c.d.left, into);
  return left + left.length + all.c.d.right;
}
// Used in the handler of a throw that comes after the whole is handed on.
function thrown(u: User, fail: boolean): string {
  const mail = u.mail;
  try {
    keep(u);
    if (fail) throw new Error("no " + u.name);
    return "fine " + mail;
  } catch (e) {
    return mail + ":" + (e as Error).message;
  } finally {
    show("finally", mail);
  }
}
function* walk(u: User): Generator<string> {
  const name = u.name;
  const home = u.home;
  yield name;
  yield home.street;
  for (const tag of home.tags) yield tag + name;
}
async function later(u: User): Promise<string> {
  const name = u.name;
  const tags = u.home.tags;
  await Promise.resolve();
  const n = keep(u);
  await null;
  return name + tags.length + n;
}
function closures(u: User): string {
  const name = u.name;
  const add = (x: string): string => name + x + u.mail;
  const street = u.home.street;
  return add(street) + [1, 2].map((n) => street + n).join("") + street;
}
function generic<T, U>(pair: [T, U], pick: (t: T) => string): [U, string] {
  const left = pair[0];
  const right = pair[1];
  return [right, pick(left) + pick(left)];
}
// A tree of plain records, walked down by reference.
type Tree = { label: string; below: Tree[] };
function depth(t: Tree): number {
  const below = t.below;
  let most = 0;
  for (const child of below) most = Math.max(most, depth(child));
  return most + 1;
}
function leftmost(t: Tree): string {
  let at = t;
  while (at.below.length > 0) at = at.below[0];
  const label = at.label;
  return label + label.length;
}
// Optional parts.
type Maybe = { inner?: { text?: string; list: number[] }; other: string | null };
function optional(m: Maybe): string {
  const inner = m.inner;
  const other = m.other;
  const text = inner?.text;
  return (text ?? "none") + (inner === undefined ? 0 : inner.list.length) + (other ?? "null") + (other === null);
}
class Store {
  private items: User[] = [];
  constructor(private readonly first: User) {}
  add(u: User): this { this.items.push(u); return this; }
  names(): string {
    const items = this.items;
    const first = this.first;
    let out = first.name;
    for (const it of items) out += it.name + first.mail;
    return out;
  }
}
// A part swapped with another, and read back.
function swapped(p: [string, string]): string {
  const [a, b] = p;
  const q: [string, string] = [b, a];
  const [c, d] = q;
  return a + b + c + d + q[0] + p[0];
}
// Of a value that a call makes, also where the way goes on to several blocks.
function made(n: number, on: boolean): string {
  const u = user(n);
  const home = u.home;
  const again = u;
  let out = "";
  if (on) out += home.tags.join("+") + u.name;
  out += u.name + home.tags.length + again.home.tags.join("-") + u.home.tags.length;
  return out;
}
// The same of a part that is taken out of it, and of an item of a pair in it.
function apart(n: number, on: boolean): string {
  const { home, pair } = user(n);
  const street = home.street;
  const [left, right] = pair;
  let out = "";
  if (on) out += street + left + right;
  return out + street + home.street.length + home.tags.join("") + left + pair[1];
}
function inside(n: number): string {
  const whole: { two: [Address, string]; n: number } = { two: [user(n).home, "s" + n], n };
  const [first, second] = whole.two;
  return first.street + second + first.tags.join("") + whole.two[1] + whole.n;
}

show(beside(user(1)));
show(wholeGoes(user(2)));
show(through(user(3)));
show(rebound(user(4), user(5)));
show(either(user(6), user(7), true), either(user(8), user(9), false));
show(pairs([["k0", user(0)], ["k1", user(1)], ["k2", user(2)], ["k3", user(3)]]));
const list = [user(20), user(21)];
show(written(list), list.length, list[1].name);
show(givenBack([user(61), user(62), user(63)]));
show(oneWay(user(64), user(65), true), oneWay(user(66), user(67), false));
const into: string[] = [];
show(deep({ a: { b: { c: { d: { left: "l", right: "r" } } } } }, into), into);
show(thrown(user(22), true), thrown(user(23), false));
show([...walk(user(24))].join(","));
show(closures(user(25)));
show(generic([user(26), 7], (u) => u.name).join("/"));
const tree: Tree = { label: "r", below: [{ label: "x", below: [{ label: "deep", below: [] }] }, { label: "y", below: [] }] };
show(depth(tree), leftmost(tree));
show(optional({ other: null }), optional({ inner: { list: [1, 2] }, other: "o" }), optional({ inner: { text: "t", list: [] }, other: "" }));
show(new Store(user(27)).add(user(28)).add(user(29)).names());
show(swapped(["p", "q"]));
show(made(31, true), made(32, false));
show(apart(33, true), apart(34, false), inside(35));
later(user(30)).then((t) => { show(t, kept.length, kept.map((u) => u.name + u.home.tags.join("")).join(",")); });
