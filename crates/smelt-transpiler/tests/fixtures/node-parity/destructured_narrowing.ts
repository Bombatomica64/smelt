// The type a name has after a destructuring assignment wrote it.
export {};
function f(xs: string[]): string {
  let x: string | null = null;
  [x] = xs.length > 0 ? xs : ["empty"];
  return x.toUpperCase();
}
console.log(f(["a"]), f([]));
function g(o: { v?: number }): number {
  let v: number | undefined = 1;
  ({ v } = o);
  return v === undefined ? -1 : v + 1;
}
console.log(g({}), g({ v: 4 }));
function h(u: string | number): string {
  let w: string | number = u;
  if (typeof w === "string") {
    [w] = [w.length];
    return "n" + (w + 1);
  }
  return "k" + w;
}
console.log(h("abc"), h(2));
let { a, ...rest } = { a: 1, b: 2, c: 3 };
({ a, ...rest } = { a: 9, b: 8, c: 7 });
console.log(a, JSON.stringify(rest));
// A part that may be absent ends what the assignment before it proved.
function late(o: { x?: number }, x?: number): string {
  if (x === undefined) {
    x = 1;
    ({ x } = o);
  }
  return `${x ?? "none"}`;
}
console.log(late({}), late({ x: 4 }), late({}, 5));
