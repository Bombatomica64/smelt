// A record put into a container of a type with fewer properties is the same
// object there. Each container has types of its own: one that shares an object
// would make every other use of its types share too.
interface Seen { a: number; b?: string }

// Writes `a` through the container and `b` through the name, and reads both back.
function show<T extends { a: number; b: string }>(o: T, there: Seen | undefined): string {
  if (there) there.a += 5;
  o.b = "y";
  return `${o.a} ${there?.a} ${there?.b} `;
}

interface MemberSlot { a: number; b?: string }
interface Member { a: number; b: string }
function member(): string {
  const o: Member = { a: 1, b: "x" };
  const set = new Set<MemberSlot>();
  set.add(o);
  return show(o, [...set][0]) + set.has(o);
}
console.log("a set", member());

interface ListedSlot { a: number; b?: string }
interface Listed { a: number; b: string }
function listed(): string {
  const o: Listed = { a: 1, b: "x" };
  const set = new Set<ListedSlot>([o]);
  return show(o, [...set][0]) + set.has(o);
}
console.log("a set of a list", listed());

interface PairSlot { a: number; b?: string }
interface Pair { a: number; b: string }
function pair(): string {
  const o: Pair = { a: 1, b: "x" };
  const pair: [PairSlot, number] = [o, 1];
  return show(o, pair[0]);
}
console.log("a tuple", pair());

interface EntrySlot { a: number; b?: string }
interface Entry { a: number; b: string }
function entry(): string {
  const o: Entry = { a: 1, b: "x" };
  const entries: Record<string, EntrySlot> = { k: o };
  return show(o, entries["k"]);
}
console.log("a record literal", entry());

interface KeyedSlot { a: number; b?: string }
interface Keyed { a: number; b: string }
function keyed(): string {
  const o: Keyed = { a: 1, b: "x" };
  const map = new Map<string, KeyedSlot>([["k", o]]);
  return show(o, map.get("k"));
}
console.log("a map's entries", keyed());

interface SpreadSlot { a: number; b?: string }
interface Spread { a: number; b: string }
function spread(): string {
  const o: Spread = { a: 1, b: "x" };
  const from: Spread[] = [o];
  const list: SpreadSlot[] = [{ a: 0 }];
  list.push(...from);
  return show(o, list[1]);
}
console.log("a pushed spread", spread());

interface JoinedSlot { a: number; b?: string }
interface Joined { a: number; b: string }
function joined(): string {
  const o: Joined = { a: 1, b: "x" };
  const from: Joined[] = [o];
  const list: JoinedSlot[] = [...from];
  return show(o, list[0]) + list.length;
}
console.log("a spread literal", joined());

interface CopiedSlot { a: number; b?: string }
interface Copied { a: number; b: string }
function copied(): string {
  const o: Copied = { a: 1, b: "x" };
  const list: CopiedSlot[] = [{ a: 0 }];
  const copy = list.with(0, o);
  return show(o, copy[0]) + list[0]?.a;
}
console.log("a copy with it", copied());

interface FilledSlot { a: number; b?: string }
interface Filled { a: number; b: string }
function filled(): string {
  const o: Filled = { a: 1, b: "x" };
  const list: FilledSlot[] = [{ a: 0 }, { a: 0 }];
  list.fill(o, 1);
  return show(o, list[1]) + list[0]?.a;
}
console.log("a filled list", filled());

interface TriedSlot { a: number; b?: string }
interface Tried { a: number; b: string }
function tried(): string {
  const o: Tried = { a: 1, b: "x" };
  const list: TriedSlot[] = [];
  try {
    list.push(o);
  } catch {
    return "threw";
  }
  return show(o, list[0]);
}
console.log("a push that may throw", tried());

interface TriedKeySlot { a: number; b?: string }
interface TriedKey { a: number; b: string }
function triedKey(): string {
  const o: TriedKey = { a: 1, b: "x" };
  const map = new Map<string, TriedKeySlot>();
  try {
    map.set("k", o);
  } catch {
    return "threw";
  }
  return show(o, map.get("k"));
}
console.log("an entry set in a try", triedKey());

interface PushedSlot { a: number; b?: string }
interface Pushed { a: number; b: string }
function pushed(): string {
  const o: Pushed = { a: 1, b: "x" };
  const list: PushedSlot[] = [];
  list.push(o);
  return show(o, list[0]);
}
console.log("a pushed record", pushed());

interface StoredSlot { a: number; b?: string }
interface Stored { a: number; b: string }
function stored(): string {
  const o: Stored = { a: 1, b: "x" };
  const list: StoredSlot[] = [{ a: 0 }];
  list[0] = o;
  return show(o, list[0]);
}
console.log("a stored element", stored());
