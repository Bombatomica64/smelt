// A dictionary kept under a property its object does not declare is one object for
// every type that object is seen as.
export {};
interface Bare { a: number }
interface Counted { a: number; by?: Record<string, number> }
const raw: Bare = { a: 1 };
const seen: Counted = raw;
seen.by = { one: 1 };
const again = raw as Counted;
if (again.by) again.by.two = 2;
console.log(Object.keys(seen.by).join(), seen.by.two, again.by === seen.by);
delete seen.by.one;
console.log(JSON.stringify(again), JSON.stringify(raw));
