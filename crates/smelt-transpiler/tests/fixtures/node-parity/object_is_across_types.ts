// Object.is between a value that may be absent and one of another type.
const same = (left: number | string | string[] | null | undefined, right: number): boolean => Object.is(left, right);
console.log(same(-0, -0), same(0, -0), same(NaN, NaN), same("0", 0), same(["a"], 0), same(null, 0), same(undefined, 0));
const list: string[] | undefined = [1].length > 0 ? ["a"] : undefined;
const absent: string[] | undefined = [1].length > 1 ? ["a"] : undefined;
const zero: number | undefined = [1].length > 0 ? -0 : undefined;
console.log(Object.is(list, -0 as any), Object.is(absent, undefined), Object.is(zero, 0), Object.is(zero, -0));
const n: number | null = [1].length > 0 ? NaN : null;
console.log(Object.is(n, NaN), Object.is(n, null), Object.is(null, n));

function rest(value: string | number | string[] | null | undefined): string {
  if (typeof value === "string" || typeof value === "number") {
    return "plain";
  }
  if (Array.isArray(value)) {
    return `list ${value.length}`;
  }
  return Object.is(value, null) ? "null" : Object.is(value, undefined) ? "undefined" : "other";
}
console.log(rest("a"), rest(1), rest(["a", "b"]), rest(null), rest(undefined));

class Money {
  amount: number;
  constructor(amount: number) {
    this.amount = amount;
  }
  valueOf(): number {
    return this.amount;
  }
}
function own(value: Money | string[]): string {
  if (Array.isArray(value)) {
    return Object.is(value.valueOf(), value) ? "same list" : "another";
  }
  return `money ${value.valueOf()}`;
}
console.log(own(["a"]), own(new Money(4)));
