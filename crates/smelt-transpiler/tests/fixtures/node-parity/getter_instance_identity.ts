// An instance read back through a getter typed as an interface is that instance.
interface Ring { next: Ring; n: number }
class Link {
  constructor(public n: number) {}
  get next(): Ring { return this; }
}
const link = new Link(3);
const other = new Link(3);

// Read directly, from both sides, and against another equal instance.
console.log(link.next === link, link === link.next, link.next === other, link.next !== link);
console.log(link.next === link.next, link.next.next === link, link.next === other.next);

// Kept in a variable, passed as an argument, held by an optional.
const seen: Ring = link;
console.log(seen === link, seen === other, seen.next === seen, Object.is(seen, link));
function same(ring: Ring, instance: Link): boolean {
  return ring === instance;
}
console.log(same(link, link), same(other, link), same(link.next, link));
const maybe: Ring | undefined = link.next;
console.log(maybe === link, maybe === other, maybe === undefined);
function pick(value: number): Link | undefined {
  return value > 0 ? link : undefined;
}

// Searched for in a list, as the interface and as the class.
const found: Ring[] = [other.next, link.next];
console.log(found.indexOf(seen), found.indexOf(link), found.lastIndexOf(other));
console.log(found.includes(link), found.includes(seen), found.includes(new Link(3)));
console.log(found.includes(pick(1)!), [link.next].includes(other), found[1] === link);

// A member of a set and a key of a map.
const members = new Set<Ring>([link, link.next, other]);
console.log(members.size, members.has(link), members.has(new Link(3)));
const names = new Map<Ring, string>();
names.set(link, "link");
console.log(names.get(link.next), names.get(other), names.has(seen));

// Held as `unknown`, which reads the getter as well.
const erased: unknown = link.next;
const instance: unknown = link;
console.log(erased === instance, erased === (other as unknown));

// An optional property, an inherited getter, a getter that answers the class.
interface Part { n: number; up?: Part }
class Base {
  constructor(public n: number) {}
  get up(): Part { return this; }
  get me(): Base { return this; }
  get again(): Base { return this.me; }
}
class Derived extends Base {}
const base = new Base(1);
const derived = new Derived(2);
console.log(base.up === base, base.up.up === base, base.up === new Base(1), base.me === base);
console.log(derived.up === derived, derived.me === derived, derived.up === base);
console.log(base.again === base, derived.again === derived, derived.again === base);

// Two interface values of one instance, neither compared with the class.
interface Store { size: number; self: Store }
class Bag {
  private items: number[] = [1, 2];
  get size(): number { return this.items.length; }
  get self(): Store { return this; }
}
function twice(bag: Bag): [Store, Store] { return [bag, bag]; }
const [first, second] = twice(new Bag());
console.log(first === second, first.self === second, first.size, twice(new Bag())[0] === first);
