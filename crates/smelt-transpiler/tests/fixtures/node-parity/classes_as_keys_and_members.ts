// Classes and functions as keys of a map and members of a set.
type AnyClass = abstract new (...args: any) => object;
type AnyCall = (...args: any[]) => any;
class Bare {} class Other {}
const names = new Map<AnyClass, string>();
names.set(Bare, "bare");
names.set(Other, "other");
names.set(Bare, "bare again");
console.log(names.get(Bare), names.get(Other), names.size);
const seen = new Set<AnyClass>([Bare]);
seen.add(Other); seen.add(Bare);
console.log(seen.has(Bare), seen.has(Other), seen.size);
function twice(value: number): number { return value * 2; }
const calls = new Set<AnyCall>();
calls.add(twice); calls.add(twice); calls.add((value) => value);
console.log(calls.has(twice), calls.size, [...calls][0](4));
export {};
