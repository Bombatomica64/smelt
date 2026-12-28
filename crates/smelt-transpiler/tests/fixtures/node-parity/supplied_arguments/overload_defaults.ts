// The body of an overload that leaves out a parameter evaluates its default.
let made = 0;
function next(): number {
  made += 1;
  return made;
}
function area(w: number): string;
function area(w: number, h: number, unit: string): string;
function area(w: number, h: number = w * 10 + next(), unit: string = `u${h}`): unknown {
  return `${w}|${h}|${unit}`;
}
console.log(area(2), area(2, 3, "m"), area(3), made);
function pick<T>(items: T[]): T[];
function pick<T>(items: T[], count: number): T[];
function pick(items: unknown[], count: number = items.length - 1): unknown {
  return items.slice(0, count);
}
console.log(pick([1, 2, 3]), pick(["a", "b"]), pick([true, false], 2), pick([1], 0));
const stored = { area, pick };
console.log(stored.area(4), stored.area(4, 5, "k"), stored.pick([7, 8]), stored.pick([7, 8], 2), made);
export {};
