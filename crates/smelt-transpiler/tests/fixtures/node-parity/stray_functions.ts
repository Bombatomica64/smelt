// A property a record does not declare, or declares narrower, may hold a function,
// alone or inside a value. It is the same function for every type the object is
// seen as.
export {};

interface PlainBare { a: number }
interface PlainFn { a: number; cb?: (n: number) => number }
function plainProperty(): void {
  const raw: PlainBare = { a: 1 };
  const seen: PlainFn = raw;
  console.log(seen.cb?.(2) ?? "no cb");
  const twice = (n: number): number => n * 2;
  seen.cb = twice;
  const again = raw as PlainFn;
  console.log(again.cb?.(4), again.cb === seen.cb, again.cb === twice, "cb" in raw);
  delete seen.cb;
  console.log((raw as PlainFn).cb, "cb" in raw);
}
plainProperty();

interface NullableBare { a: number }
interface NullableFn { a: number; cb?: ((n: number) => number) | null }
function nullableProperty(): void {
  const raw: NullableBare = { a: 1 };
  const seen: NullableFn = raw;
  seen.cb = null;
  console.log((raw as NullableFn).cb);
  seen.cb = (n) => n * 2;
  console.log((raw as NullableFn).cb?.(4), (raw as NullableFn).cb === seen.cb);
}
nullableProperty();

interface CompoundBare { a: number }
interface CompoundFn { a: number; cb?: (n: number) => number }
function compoundProperty(): void {
  const raw: CompoundBare = { a: 1 };
  const seen: CompoundFn = raw;
  seen.cb ??= (n) => n + 10;
  seen.cb ??= (n) => n + 20;
  console.log((raw as CompoundFn).cb?.(1), Object.keys(raw).join(), JSON.stringify(raw));
}
compoundProperty();

interface UnionBare { a: number }
interface UnionEither { a: number; v?: ((n: number) => number) | string }
function unionProperty(): void {
  const raw: UnionBare = { a: 1 };
  const seen: UnionEither = raw;
  seen.v = (n) => n - 1;
  const again = raw as UnionEither;
  console.log(typeof again.v === "function" ? again.v(3) : again.v, again.v === seen.v);
  again.v = "text";
  console.log(typeof seen.v === "function" ? 0 : seen.v);
}
unionProperty();

interface WiderOne { a: number; cb: (n: number) => number }
interface WiderTwo { a: number; cb: ((n: number) => number) | string }
function widerProperty(): void {
  const one: WiderOne = { a: 1, cb: (n) => n * 2 };
  function rename(o: WiderTwo): void { console.log(typeof o.cb); o.cb = "text"; }
  function restore(o: WiderTwo): void { o.cb = (n) => n * 7; }
  rename(one);
  console.log(JSON.stringify(one));
  try { console.log(one.cb(2)); } catch (error) { console.log(error instanceof TypeError); }
  restore(one);
  console.log(one.cb(2));
}
widerProperty();

interface UnknownOne { a: number; cb: (n: number) => number }
interface UnknownAny { a: number; cb: unknown }
function unknownProperty(): void {
  const one: UnknownOne = { a: 1, cb: (n) => n * 2 };
  function look(o: UnknownAny): void { console.log(typeof o.cb); o.cb = 3; console.log(typeof o.cb); o.cb = (n: number) => n * 7; }
  look(one);
  console.log(one.cb(2));
}
unknownProperty();

interface LaterBare { a: number }
interface LaterLater { a: number; load?: (n: number) => Promise<string> }
async function laterProperty(): Promise<void> {
  const raw: LaterBare = { a: 1 };
  const seen: LaterLater = raw;
  seen.load = async (n) => { await Promise.resolve(); return "n" + n; };
  const again = raw as LaterLater;
  console.log(await again.load?.(7), again.load === seen.load);
}
await laterProperty();

interface ThrowsBare { a: number }
interface ThrowsRisky { a: number; parse?: (text: string) => number }
function throwsProperty(): void {
  const raw: ThrowsBare = { a: 1 };
  const seen: ThrowsRisky = raw;
  seen.parse = (text) => { if (text === "") throw new RangeError("empty"); return text.length; };
  const again = raw as ThrowsRisky;
  console.log(again.parse?.("abc"), again.parse === seen.parse);
  try { again.parse?.(""); } catch (error) { console.log(error instanceof RangeError, (error as Error).message); }
}
throwsProperty();

interface ListBare { a: number }
interface ListFns { a: number; cbs?: ((n: number) => number)[] }
function listProperty(): void {
  const raw: ListBare = { a: 1 };
  const seen: ListFns = raw;
  const twice = (n: number): number => n * 2;
  seen.cbs = [twice];
  const again = raw as ListFns;
  again.cbs?.push((n) => n + 1);
  console.log(seen.cbs.length, seen.cbs[1]?.(4), again.cbs?.[0] === twice, again.cbs === seen.cbs);
}
listProperty();

interface TupleBare { a: number }
interface TuplePair { a: number; pair?: [string, (n: number) => number] }
function tupleProperty(): void {
  const raw: TupleBare = { a: 1 };
  const seen: TuplePair = raw;
  seen.pair = ["twice", (n) => n * 2];
  const again = raw as TuplePair;
  if (again.pair) console.log(again.pair[0], again.pair[1](4), again.pair[1] === seen.pair[1]);
}
tupleProperty();

interface SetBare { a: number }
interface SetFns { a: number; on?: Set<(n: number) => number> }
function setProperty(): void {
  const raw: SetBare = { a: 1 };
  const seen: SetFns = raw;
  const twice = (n: number): number => n * 2;
  seen.on = new Set([twice]);
  const again = raw as SetFns;
  again.on?.add((n) => n + 1);
  console.log(seen.on.size, seen.on.has(twice), [...seen.on].map((f) => f(3)).join(), again.on === seen.on);
}
setProperty();

interface MapBare { a: number }
interface MapFns { a: number; by?: Map<string, (n: number) => number> }
function mapProperty(): void {
  const raw: MapBare = { a: 1 };
  const seen: MapFns = raw;
  seen.by = new Map([["twice", (n: number) => n * 2]]);
  const again = raw as MapFns;
  again.by?.set("next", (n) => n + 1);
  console.log(seen.by.size, seen.by.get("next")?.(4), again.by?.get("twice") === seen.by.get("twice"));
}
mapProperty();

interface DictBare { a: number }
interface DictFns { a: number; by?: Record<string, (n: number) => number> }
function dictProperty(): void {
  const raw: DictBare = { a: 1 };
  const seen: DictFns = raw;
  seen.by = { twice: (n) => n * 2 };
  const again = raw as DictFns;
  if (again.by) again.by.next = (n) => n + 1;
  console.log(Object.keys(seen.by).join(), seen.by.next?.(4), again.by?.twice === seen.by.twice);
}
dictProperty();

interface NestedBare { a: number }
interface NestedFns { a: number; rows?: { [name: string]: ((n: number) => number)[] } }
function nestedProperty(): void {
  const raw: NestedBare = { a: 1 };
  const seen: NestedFns = raw;
  seen.rows = { x: [(n) => n * 2] };
  const again = raw as NestedFns;
  again.rows?.x?.push((n) => n + 1);
  console.log(seen.rows.x?.length, seen.rows.x?.[1]?.(4));
}
nestedProperty();

interface RecordBare { a: number }
interface RecordInner { run: (n: number) => number; count: number }
interface RecordHeld { a: number; inner?: RecordInner }
function recordProperty(): void {
  const raw: RecordBare = { a: 1 };
  const seen: RecordHeld = raw;
  seen.inner = { run: (n) => n * 3, count: 0 };
  const again = raw as RecordHeld;
  if (again.inner) { again.inner.count += 1; again.inner.run = (n) => n * 5; }
  console.log(seen.inner.count, seen.inner.run(2), again.inner?.run === seen.inner.run);
}
recordProperty();
