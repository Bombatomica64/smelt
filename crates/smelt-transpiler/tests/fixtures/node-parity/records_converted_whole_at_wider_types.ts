// Records with a property that is no view at other type arguments: a union, a tuple, a
// dictionary of records. What one holds is still one object.
interface Box<V> { value: V }

interface Either<V> { item: Box<V> | string }
function renameEither(page: Either<unknown>): void {
  if (typeof page.item !== "string") page.item.value = "new";
}
const inEither: Box<string> = { value: "old" };
const either: Either<string> = { item: inEither };
renameEither(either);
console.log(inEither.value, either.item === inEither);
const eitherText: Either<string> = { item: "text" };
renameEither(eitherText);
console.log(eitherText.item);

interface Mixed<V> { items: (Box<V> | string)[] }
function renameMixed(page: Mixed<unknown>): void {
  for (const item of page.items) if (typeof item !== "string") item.value = "new";
}
const inMixed: Box<string> = { value: "old" };
const mixed: Mixed<string> = { items: [inMixed, "text"] };
renameMixed(mixed);
console.log(inMixed.value, mixed.items.length, mixed.items[0] === inMixed);

interface Pair<V> { pair: [Box<V>, number]; by: Record<string, Box<V>> }
function renamePair(page: Pair<unknown>): void {
  page.pair[0].value = "new";
  page.by["k"]!.value = "new";
}
const inPair: Box<string> = { value: "old" };
const inBy: Box<string> = { value: "old" };
const by: Record<string, Box<string>> = { k: inBy };
const pair: Pair<string> = { pair: [inPair, 1], by };
renamePair(pair);
console.log(inPair.value, inBy.value, pair.by === by, pair.pair[1]);

interface Chain<V> { value: V; next?: Chain<V> | string }
function length(chain: Chain<unknown>): number {
  return chain.next !== undefined && typeof chain.next !== "string" ? 1 + length(chain.next) : 1;
}
const chain: Chain<number> = { value: 1, next: { value: 2, next: "end" } };
console.log(length(chain));

// Made by a generic function and seen at `unknown` on the way.
interface Link<V> { value: V; next?: Link<V> }
function count(link: Link<unknown>): number {
  return link.next ? 1 + count(link.next) : 1;
}
function counted<T>(value: T): [number, Link<T>] {
  const link: Link<T> = { value, next: { value } };
  return [count(link), link];
}
const [links, made] = counted("a");
console.log(links, made.next!.value.length);

function clear(link: Link<unknown>): number {
  link.value = undefined;
  return link.next ? 1 + clear(link.next) : 1;
}
function cleared<T>(value: T): Link<T> {
  const link: Link<T> = { value, next: { value } };
  clear(link);
  return link;
}
const empty = cleared("a");
console.log(empty.value === undefined, empty.next!.value === undefined);
