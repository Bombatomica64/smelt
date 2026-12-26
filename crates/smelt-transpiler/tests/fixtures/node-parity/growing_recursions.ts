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

// The callback given to the inner call takes the grown type.
function run<T>(f: (x: T) => T, v: T, n: number): T {
  if (n > 0) run((x: T[]) => x.concat([v]), [v], n - 1);
  return f(v);
}
function grown<T>(f: (x: T[]) => number, v: T, n: number): number {
  return n > 0 ? grown((x: T[][]) => x.length + f(x[0]), [v], n - 1) : f([v, v]);
}
console.log(run((x: number) => x + 1, 4, 3), run((s: string) => s + "!", "h", 2));
console.log(grown((x: number[]) => x.length * 10, 1, 0), grown((x: string[]) => x.length * 10, "a", 1));
