// A `catch` that binds nothing has still caught its error: a later error the
// runtime raises itself is not reported as the earlier one.
function put(xs: unknown[], value: unknown): void {
  xs.push(value);
}
function fail(): number {
  throw new RangeError("first");
}
const callback: () => number = fail;
function caught(): string {
  try {
    [1].forEach(() => {
      callback();
    });
  } catch {
    return "one";
  }
  return "none";
}
function last(xs: string[]): string {
  return xs[1].toUpperCase();
}
interface User {
  name: string;
}
function named(users: Record<string, User>, key: string): string {
  return users[key].name;
}

console.log(caught());
const words = ["a"];
put(words, undefined);
try {
  console.log(last(words));
} catch (error) {
  console.log((error as Error).name);
}
console.log(caught());
try {
  console.log(named({ a: { name: "a" } }, "b"));
} catch (error) {
  console.log((error as Error).name);
}
