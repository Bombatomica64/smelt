// Numbers and booleans of an object, written through a wider type of it, first with a
// value of another type and then with one of their own.
class Holder<V> {
  label = "h";
  count = 1;
  open = true;
  value: V;
  constructor(value: V) {
    this.value = value;
  }
}
class Single {
  label = "s";
  count = 1;
  open = true;
}
class Tally extends Holder<number> {
  size = 3;
}
interface Loose {
  label: string;
  count: number | string;
  open: unknown;
}
interface Wide {
  count: number | string;
  size: unknown;
}
interface Valued {
  value: unknown;
  count: number | string;
  open: unknown;
}
function seen(value: unknown): string {
  return `${typeof value} ${String(value)}`;
}
function show(name: string, holder: Holder<number>): void {
  console.log(name, seen(holder.value), seen(holder.count), seen(holder.open));
  console.log(JSON.stringify(holder), Object.keys(holder).join());
}

const narrow = new Holder<number>(1);
const wide: Holder<unknown> = narrow;
wide.value = "x";
show("generic", narrow);
wide.value = 4;
if (typeof wide.value === "number") wide.value++;
show("generic", narrow);
console.log(narrow.value + 1);

const union: Holder<number | string> = narrow;
union.value += "y";
show("text added", narrow);
union.value = 1;
union.count++;
union.count += 2;
union.open = !union.open;
show("own type", narrow);
console.log(narrow.value + narrow.count, wide.count);

const held = new Holder<number>(2);
const valued: Valued = held;
valued.count = 5;
valued.value = 6;
valued.open = false;
console.log(held.count + held.value, held.open);
held.count = 8;
held.value++;
held.open = true;
console.log(seen(valued.count), seen(valued.value), seen(valued.open));
valued.count = "lots";
valued.value = null;
valued.open = "ajar";
show("generic as interface", held);
held.count = 1;
held.value = 2;
held.open = false;
show("own type", held);
console.log(seen(valued.count), seen(valued.value), seen(valued.open));

const single = new Single();
const loose: Loose = single;
function describe(name: string): void {
  console.log(name, seen(single.count), seen(single.open), seen(loose.count), seen(loose.open));
  console.log(JSON.stringify(single), Object.keys(single).join());
}
loose.count = "many";
loose.open = null;
describe("not generic");
loose.count = 7;
if (typeof loose.count === "number") loose.count++;
loose.open = false;
describe("not generic");
console.log(single.count + 1, single.open ? "open" : "closed");
loose.count = "again";
single.count = 3;
single.count++;
describe("own type");
loose.count += "!";
describe("text added");

const tally = new Tally(5);
const base: Holder<unknown> = tally;
const sized: Wide = tally;
base.value = "base";
sized.size = "large";
sized.count = "few";
show("subclass", tally);
console.log(seen(tally.size), seen(base.count));
base.value = 6;
sized.size = 8;
sized.count = 9;
show("subclass", tally);
console.log(tally.size + tally.value + tally.count);
