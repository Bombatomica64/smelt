// A record with a function over `I | V` has no such function type at other type
// arguments. It is reached through a record or an instance seen at `unknown`: what one of
// their functions gives, what they hold, and a list of either.

interface Given<V> { own: V; match: <I>(value: I | V) => boolean }
interface GivesOne<V> { own: V; get: () => Given<V>; maybe?: () => Given<V> | undefined }
interface GivesList<V> { own: V; all: () => Given<V>[] }
function readGiven(one: GivesOne<unknown>, list: GivesList<unknown>): void {
  one.own = "n";
  list.own = "l";
  console.log(one.get().match("x"), one.get().match(2), one.maybe?.()?.match("x"));
  console.log(list.all()[0]!.match("x"), list.all().length);
}
const given: Given<string> = { own: "a", match: (value) => value === "x" };
const one: GivesOne<string> = { own: "a", get: () => given, maybe: () => given };
const list: GivesList<string> = { own: "a", all: () => [given] };
readGiven(one, list);
console.log(one.own, list.own, given.own);

interface Held<V> { own: V; match: <I>(value: I | V) => boolean }
interface Holds<V> { own: V; held: Held<V>; more: Held<V>[] }
function readHeld(holder: Holds<unknown>): void {
  holder.own = "n";
  console.log(holder.held.match("x"), holder.more[0]!.match("y"));
}
const held: Held<string> = { own: "a", match: (value) => value === "x" };
const holds: Holds<string> = { own: "a", held, more: [held] };
readHeld(holds);
console.log(holds.own, held.own);

// The union is over the function's own parameter alone: the record is seen in place.
interface Own<V> { own: V; match: <I>(value: I | string) => boolean }
interface GivesOwn<V> { own: V; get: () => Own<V> }
function writeOwn(giver: GivesOwn<unknown>): void {
  giver.get().own = "w";
  console.log(giver.get().match("x"));
}
const own: Own<string> = { own: "a", match: (value) => value === "x" };
writeOwn({ own: "a", get: () => own });
const giver: GivesOwn<string> = { own: "a", get: () => own };
writeOwn(giver);
console.log(giver.get().own, own.own);

// A class knows its parameters by name, and spells the function at them.
interface InClass<V> {
  own: V;
  has: <I>(value: I | V) => boolean;
  pick: <I>(value: I | V) => I | V;
  map(value: V): V;
}
class Keeper<V, T> {
  kept: InClass<V>;
  other: T;
  constructor(kept: InClass<V>, other: T) { this.kept = kept; this.other = other; }
}
function writeKept(keeper: Keeper<unknown, unknown>): void {
  console.log(keeper.kept.has("x"), keeper.kept.has(true), keeper.kept.pick("p"), keeper.kept.pick(4), keeper.kept.map("q"));
  keeper.kept.own = "n";
  keeper.other = 5;
}
const kept: InClass<string> = { own: "a", has: (value) => value === "x", pick: (value) => value, map: (value) => value + "?" };
const keeper = new Keeper<string, number>(kept, 3);
writeKept(keeper);
kept.own += "!";
console.log(kept.own, keeper.kept.own, keeper.kept === kept, keeper.other);
