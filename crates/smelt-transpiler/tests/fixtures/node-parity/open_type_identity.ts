// An object seen as `{}` is the object itself, and so is one seen through `T & {}` or `P = {}`.
const source = { a: 1, b: "x" };
const seen: {} = source;
source.a = 2;
console.log(JSON.stringify(seen), seen === source, Object.keys(seen).join());
const back = seen as { a: number; b: string };
back.a = 3;
console.log(source.a);
function same(a: {}, b: {}): boolean {
  return a === b;
}
console.log(same(source, seen), same(1, 1), same("a", "b"), same({}, {}));
function add(target: {}): void {
  Object.assign(target, { c: 4 });
}
add(source);
console.log(JSON.stringify(source), "c" in source);
if (typeof seen === "object" && "a" in seen) console.log(seen.a);
