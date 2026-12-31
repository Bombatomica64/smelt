// A record that holds itself, seen at a wider type argument: what is written through
// the wider name reaches every object behind it.
interface Link<V> { value: V; next?: Link<V> }
function fill(link: Link<unknown>): void {
  let at: Link<unknown> | undefined = link;
  while (at) { at.value = "n"; at = at.next; }
}
const last: Link<string> = { value: "b" };
const first: Link<string> = { value: "a", next: last };
fill(first);
console.log(first.value, last.value, first.next === last);

// The object itself at run time.
const loop: Link<string> = { value: "a" };
loop.next = loop;
function turn(link: Link<unknown>): boolean {
  link.value = "t";
  const next = link.next;
  if (next) { next.value = "u"; }
  return next === link;
}
console.log(turn(loop), loop.value, loop.next === loop, loop.next?.next?.value);

// Put in through the wider name, and taken out.
function grow(link: Link<unknown>): void { link.next = { value: 5, next: link }; }
function cut(link: Link<unknown>): void { link.next = undefined; }
const grown: Link<number> = { value: 1 };
grow(grown);
console.log(grown.next?.value, grown.next?.next === grown, grown.next?.next?.value);
cut(grown);
console.log(grown.next);

// Two records that hold each other.
interface Left<V> { value: V; right?: Right<V> }
interface Right<V> { held: V; left?: Left<V> }
function both(left: Left<unknown>): void {
  left.value = "l";
  if (left.right) {
    left.right.held = "r";
    if (left.right.left) { left.right.left.value = "ll"; }
  }
}
const inner: Left<string> = { value: "c" };
const right: Right<string> = { held: "b", left: inner };
const left: Left<string> = { value: "a", right };
both(left);
console.log(left.value, right.held, inner.value, left.right === right, right.left === inner);
right.left = left;
both(left);
console.log(left.value, right.held, left.right?.left === left);

// From code that is generic itself.
function through<T>(link: Link<T>): boolean { fill(link); return link.next?.next === link; }
const ring: Link<string> = { value: "a", next: { value: "b" } };
if (ring.next) { ring.next.next = undefined; }
console.log(through(ring), ring.value, ring.next?.value);

// The type arguments change places on the way.
interface Swap<A, B> { a: A; b: B; other?: Swap<B, A> }
function mark(swap: Swap<unknown, unknown>): void {
  swap.a = "x";
  if (swap.other) { swap.other.a = 7; swap.other.b = "y"; }
}
const odd: Swap<number, string> = { a: 1, b: "o" };
const even: Swap<string, number> = { a: "e", b: 2, other: odd };
mark(even);
console.log(even.a, even.b, odd.a, odd.b, even.other === odd);
