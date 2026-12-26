// What a function asks of a value of its type parameter that may be missing.
function asNumber<T>(value: T | null | undefined): number {
  return Number(value);
}

function plainNumber<T>(value: T): number {
  return Number(value);
}

function isFalsy<T>(value: T | null | undefined): boolean {
  return !value;
}

function kindOfNumber<T>(value: T | null | undefined): boolean[] {
  return [Number.isNaN(value), Number.isFinite(value), Number.isInteger(value)];
}

function tagOf<T>(value: T | null | undefined): string {
  return Object.prototype.toString.call(value);
}

function textOf<T>(value: T | null | undefined): string {
  return String(value);
}

function typeOf<T>(value: T | null | undefined): string {
  return typeof value;
}

function isDate<T>(value: T | null | undefined): boolean {
  return value instanceof Date;
}

function same<T>(left: T | null | undefined, right: T | null | undefined): boolean[] {
  return [left === right, left == right, Object.is(left, right)];
}

// An `unknown` stands for the parameter: the absence it holds is one too.
function whichAbsence<T>(value: T | null | undefined): boolean[] {
  return [value === null, value === undefined, value == null];
}

function forwards<T>(value: T): boolean[] {
  return whichAbsence(value);
}

function forwardsEach<T>(values: T[]): boolean[][] {
  return values.map((value) => whichAbsence(value));
}

// No type parameter stands for a function value, in a list of them neither.
function reversed<T>(items: T[]): number {
  items.reverse();
  return items.length;
}

function emptied<T>(items: Map<string, T>): number {
  items.clear();
  return items.size;
}

function counted<T>(items: T[]): number {
  items.reverse();
  return items.length;
}

function questions<T>(value: T | null | undefined): void {
  console.log(asNumber(value), isFalsy(value), kindOfNumber(value), tagOf(value));
  console.log(textOf(value), typeOf(value), isDate(value), same(value, value));
}

console.log(asNumber(7), asNumber("7"), asNumber(""), asNumber(true), asNumber(new Date(5)));
console.log(asNumber<number>(null), asNumber<number>(undefined), plainNumber("0x10"), plainNumber(null));
console.log(isFalsy(0), isFalsy("a"), isFalsy([]), isFalsy<string>(null), isFalsy<string>(undefined));
console.log(kindOfNumber(NaN), kindOfNumber(1.5), kindOfNumber<number>(null), kindOfNumber("1"));
console.log(tagOf([1]), tagOf<number>(null), tagOf<number>(undefined), tagOf(new Date(0)));
console.log(textOf(1), textOf<string>(null), textOf<string>(undefined), typeOf(1), typeOf<string>(null));
console.log(typeOf<string>(undefined), isDate(new Date(0)), isDate(1), isDate<Date>(null));
console.log(same(NaN, NaN), same<number>(null, undefined), same<number>(null, null), same("a", "a"));
questions(3);
questions<string>(null);
questions<string>(undefined);

const mixed: unknown[] = [null, undefined, 1];
for (const value of mixed) {
  console.log(whichAbsence(value), forwards(value));
}
console.log(forwardsEach(mixed), forwardsEach([1]), forwards(null), forwards(undefined), forwards(2));

const step = (value: number): number => value + 1;
const twice = (value: number): number => value * 2;
const steps = [step, twice];
console.log(reversed(steps), steps[0] === twice, steps[1](1));
console.log(emptied(new Map([["step", step]])), counted([1, 2, 3]));
