interface Shape { area(): number }
type Maker = new () => Shape;
const Box = ((size: number) => class Box { area() { return size; } twin() { return new Box().area() + 1; } })(4);
type Box = { note: string };
function area() { return new Box().area(); }
function inner() { class Box { area() { return 99; } } return new Box().area(); }
class Plain { area() { return 5; } }
const more: Maker[] = [Plain];
const list: Maker[] = [Box, Plain, ...more];
const maybe: (Maker | undefined)[] = [Box, undefined];
console.log(area(), inner(), new Box().twin(), list.map((C) => new C().area()), maybe.map((C) => (C ? new C().area() : 0)));
const pair: [Maker, number] = [Box, 1];
console.log(new pair[0]().area(), new Box() instanceof Box);
const items: Iterable<number>[] = [new Set([1, 2]), [3]];
for (const item of items) console.log([...item]);
