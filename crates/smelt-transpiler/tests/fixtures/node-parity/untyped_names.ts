// Each record type has one way to a name without a type, and no other.
function put(target: any, value: any): void { target.x = value; }

// The value a record was read from still names it.
interface Read { x: number; read: number }
const raw: any = [{ x: 1, read: 2 }][0];
const out = raw as Read;
raw.x = "alias";
console.log(out.x);

// What `JSON.parse` made has a second name here.
interface Parsed { x: number; parsed: number }
const loose: any = JSON.parse('{"x":1,"parsed":2}');
const typed: Parsed = loose;
loose.x = "parsed";
console.log(typed.x);

// A type parameter goes to `any` in a function it is handed to.
interface Given { x: number; given: number }
function erase<T>(value: T): void { put(value, "parameter"); }
function hand<U>(value: U): U { erase(value); return value; }
const given: Given = { x: 1, given: 2 };
console.log(hand(given).x, given.x);

// A second record type, and a third.
interface First { x: number; first: number }
interface Second { x: number; second?: number }
interface Third { x: number; third?: number }
function third(value: Third): void { put(value, "third"); }
function second(value: Second): void { third(value); }
const first: First = { x: 1, first: 2 };
second(first);
console.log(first.x);

// Inside another object.
interface Inner { x: number; inner: number }
interface Holder { held: Inner }
const holder: Holder = { held: { x: 1, inner: 2 } };
function dig(value: unknown): void { put((value as { held: unknown }).held, "nested"); }
dig(holder);
console.log(holder.held.x);

// A method whose parameter has no type where it is written.
interface Taken { x: number; taken: number }
interface Sink { take: (one: Taken) => void }
class Writer { take(one: any): void { one.x = "method"; } }
const sink: Sink = new Writer();
const taken: Taken = { x: 1, taken: 2 };
sink.take(taken);
console.log(taken.x);

// A function seen at another parameter type.
interface Called { x: number; called: number }
const change: (one: Called) => void = (one: any) => { one.x = "function"; };
const called: Called = { x: 1, called: 2 };
change(called);
console.log(called.x);

// The elements of a list, and of a map.
interface Listed { x: number; listed: number }
const list: Listed[] = [{ x: 1, listed: 2 }];
put((list as unknown[])[0], "listed");
console.log(list[0]!.x);
interface Mapped { x: number; mapped: number }
const map = new Map<string, Mapped>([["a", { x: 1, mapped: 2 }]]);
put(map.get("a"), "mapped");
console.log(map.get("a")!.x);

// A variable a closure takes.
interface Closed { x: number; closed: number }
const closed: Closed = { x: 1, closed: 2 };
const later = (): void => put(closed, "closed");
later();
console.log(closed.x);

// What a generator gives.
interface Yielded { x: number; yielded: number }
const yielded: Yielded = { x: 1, yielded: 2 };
function* give(): Generator<any> { yield yielded; }
for (const one of give()) put(one, "yielded");
console.log(yielded.x);

// `Object.assign`.
interface Assigned { x: number; assigned: number }
const assigned: Assigned = { x: 1, assigned: 2 };
Object.assign(assigned as any, { x: "assigned" });
console.log(assigned.x);

// The two types of a pair, the other way round.
interface Left { x: number; left?: number }
interface Right { x: number; right?: number }
const left: Left = { x: 1, left: 2 };
const pair: [Left, Right] = [left, { x: 3 }];
const swapped: [Right, Left] = pair;
put(swapped[0], "swapped");
console.log(left.x);
