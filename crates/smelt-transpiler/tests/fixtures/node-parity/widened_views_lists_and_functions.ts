// The lists and the functions an object of a generic class holds, through a handle at
// type arguments it was not built at: one list, and the functions the object has.
class Shelf<T> {
  items: T[] = [];
  held: { at: T; more: T[] } | undefined;
  maybe?: (value: T) => string;
  none: ((value: T) => string) | null = null;
  show: (value: T) => string = (value) => `show ${value}`;
  later: () => Promise<T> = async () => this.value;
  constructor(public value: T) {}
}

const built = new Shelf<number | string>(12);
const untyped: any = built;
const seen: Shelf<number> = untyped;
const wide: Shelf<unknown> = untyped;
built.items.push(3);
seen.items.push(1);
const held = seen.items;
held.push(2);
wide.items.push(4);
console.log(built.items.length, held.length, seen.items === held, built.items.slice(0, 3));
held.length = 1;
const old = built.items;
seen.items = [7, 8];
built.items.push(9);
console.log(old, seen.items.length, wide.items, built.items);
seen.held = { at: 5, more: [1] };
console.log(built.held, seen.held.at);

console.log(seen.maybe?.(1), wide.maybe === undefined, seen.none === null);
built.maybe = (value) => `maybe ${value}`;
built.none = (value) => `none ${value}`;
console.log(seen.maybe?.(1), wide.maybe?.(2), seen.none?.(3));
seen.maybe = (value) => `put ${value}`;
console.log(built.maybe?.(4));
seen.maybe = undefined;
console.log(built.maybe === undefined, wide.maybe === undefined);
console.log(seen.show(1), wide.show(2));
seen.show = (value) => `new ${value}`;
console.log(built.show(5));
async function main(): Promise<void> { console.log(await seen.later(), await wide.later()); }
main();
