// `f.call(receiver, ...args)`: the receiver is no argument, a spread tuple is
// its elements, and an argument left out is `undefined`.
function called<Args extends unknown[], R>(step: (...args: Args) => R): (...args: Args) => R {
  return function (this: any, ...args: Args): R { return step.call(this, ...args); };
}
function applied<Args extends unknown[], R>(step: (...args: Args) => R): (...args: Args) => R {
  return function (this: any, ...args: Args): R { return step.apply(this, args); };
}
const none = (): string => "none";
const one = (n: number): number => n + 1;
const two = (n: number, text: string): string => text + n;
console.log(called(none)(), called(one)(1), called(two)(1, "a"));
console.log(applied(none)(), applied(one)(1), applied(two)(1, "a"));

const label = function (this: { name: string }, a: number, b?: string): string {
  return `${this.name}:${a}:${b}`;
};
const pair: [number, string] = [4, "z"];
console.log(label.call({ name: "o" }, ...pair), label.call({ name: "p" }, 5));

const list = [7, 8, 9];
const sum = (a: number, b: number): number => a * 10 + b;
console.log(sum.call(undefined, ...(list as [number, number])), sum.call(null, 1, ...([2] as [number])));
const count = (...ns: number[]): number => ns.length;
console.log(count.call(null, ...list), count.call(null, 1, ...list, 2));
interface Counted { (...ns: number[]): number; seen: number }
const counted: Counted = Object.assign((...ns: number[]) => ns.length, { seen: 3 });
console.log(counted.call(null, ...list), counted.seen);

let order = "";
const mark = <T>(text: string, value: T): T => { order += text; return value; };
console.log(sum.call(mark("a", null), ...mark("b", [1, 2] as [number, number])), order);

class Box {
  constructor(public n: number) {}
  add(a: number, unit?: string): string { return `${this.n + a}:${unit}`; }
  static make(a: number, unit?: string): string { return `${a}/${unit}`; }
}
const box = new Box(5);
const other = new Box(9);
console.log(Box.prototype.add.call(other, ...pair), Box.prototype.add.call(other, 1));
console.log(box.add.call(other, 1), box.add.apply(other, [1, "q"]), box.add.apply(other, [1]));
const add = box.add;
console.log(add.call(other, 1), add.call(other, ...pair));
console.log(Box.make.call(Box, 1), Box.make.call(null, 1, "t"));
const free = (a: number, unit?: string): string => `${a}|${unit}`;
console.log(free.call(null, 1), free.call(box, 2), free.call(undefined, 3, "x"));
