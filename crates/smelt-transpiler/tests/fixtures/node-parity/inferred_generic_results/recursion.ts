// A function that returns what it calls itself for.
function deep<T>(value: T, n: number): { value: T; n: number } {
  return n > 0 ? deep(value, n - 1) : { value, n };
}
console.log(deep("d", 3));
function last<T>(items: T[], at: number) {
  if (at < items.length - 1) {
    const next: { item: T; steps: number } = last(items, at + 1);
    return { item: next.item, steps: next.steps + 1 };
  }
  return { item: items[at]!, steps: 0 };
}
console.log(last(["a", "b", "c"], 0), last([1], 0));
function build<T>(items: T[]) {
  const go = (i: number): number => (i < items.length ? 1 + go(i + 1) : 0);
  return { items, length: go(0) };
}
console.log(build([1, 2, 3]), build(["x"]).length);
function twice<T>(value: T, again: boolean) {
  const made = { value, again };
  if (again) {
    const inner = pairOf(value);
    return { value: inner.left, again: false };
  }
  return made;
}
function pairOf<T>(value: T) {
  return { left: value, right: value };
}
console.log(twice(1, true), twice("t", false));
export {};
