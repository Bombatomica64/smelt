// The reads, forms and calls around an arm that `never` leaves out.
type State<T> = { matched: true; value: T } | { matched: false; value: undefined; seen: number };
// A branch that is never taken still compiles.
function read(s: State<never>): string {
  if (s.matched) return s.value;
  return `none ${s.value}`;
}
function either(s: State<never>): number {
  switch (s.matched) {
    case true: return s.value;
    case false: return s.seen;
  }
}
console.log(read({ matched: false, value: undefined, seen: 3 }), either({ matched: false, value: undefined, seen: 3 }));
// Every arm goes, and one arm is left that is a union itself.
type Only<T> = { a: true; value: T } | { b: true; other: T };
type Inner = { k: "x"; x: number } | { k: "y"; y: string };
type Nested<T> = { on: true; value: T } | Inner;
function count(list: Only<never>[]): number { return list.length; }
function show(n: Nested<never>): string { return "on" in n ? "on" : n.k === "x" ? `x${n.x}` : `y${n.y}`; }
console.log(count([]), show({ k: "x", x: 1 }), show({ k: "y", y: "s" }));
const list: Nested<number>[] = [{ on: true, value: 3 }];
const narrow: Nested<never> = { k: "x", x: 2 };
list.push(narrow);
console.log(JSON.stringify(list), list[1] === narrow);
// A generic function called at `never`: one object, whichever type reads it.
function make<T>(): State<T> { return { matched: false, value: undefined, seen: 0 }; }
function touch(s: State<number>): void { if (!s.matched) s.seen += 1; }
const none: State<never> = make();
const wide: State<number> = none;
touch(wide);
touch(none);
if (!wide.matched) wide.seen += 10;
console.log(wide === none, JSON.stringify(none), JSON.stringify(wide), JSON.stringify(make<never>()));
// Only a required property of type `never` leaves an arm out.
type Opt<T> = { some: true; got?: T } | { some: false; why: string };
type Und<T> = { some: true; got: T | undefined } | { some: false; why: string };
function o(s: Opt<never>): string { return s.some ? `some ${JSON.stringify(s)}` : s.why; }
function u(s: Und<never>): string { return s.some ? `some ${String(s.got)}` : s.why; }
console.log(o({ some: true }), o({ some: false, why: "a" }), u({ some: true, got: undefined }), u({ some: false, why: "b" }));
