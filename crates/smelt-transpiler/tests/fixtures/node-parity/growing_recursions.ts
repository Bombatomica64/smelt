// Recursions that call a generic function at a larger type each time.
function depth<T>(value: T, n: number): number {
  return n >= 3 ? n : depth([value], n + 1);
}
function nest<T>(value: T, n: number): string {
  return n >= 2 ? JSON.stringify(value) : nest({ inner: value }, n + 1);
}
function even<T>(value: T, n: number): string {
  return n === 0 ? JSON.stringify(value) : odd([value], n - 1);
}
function odd<T>(value: T, n: number): string {
  return n === 0 ? "odd" : even(value, n - 1);
}
// At its own type, one instance is enough.
function last<T>(values: T[], at: number): T {
  return at === values.length - 1 ? values[at] : last(values, at + 1);
}

console.log(depth(1, 0), depth("a", 1));
console.log(nest("a", 0), nest(1, 1));
console.log(even("x", 4), even(2.5, 3));
console.log(last([1, 2, 3], 0) + 1, last(["a", "b"], 0).toUpperCase());
