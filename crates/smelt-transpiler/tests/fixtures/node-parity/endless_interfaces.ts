export {};
// Each value holds one of a larger type, so no set of Rust structs has them all.
interface Nest<T> { value: T; next?: Nest<T[]> }
const nest: Nest<string> = { value: "a", next: { value: ["b"], next: { value: [["c", "d"]] } } };
console.log(nest.value.toUpperCase(), nest.next?.value.length, nest.next?.next?.value[0]?.join("-"));
// One object, by whichever name it is read and written.
const inner: Nest<string[]> | undefined = nest.next;
if (inner) inner.value.push("late");
console.log(nest.next?.value.join(), inner === nest.next);
nest.value = "zed";
console.log(nest.value.length, JSON.stringify(nest));
// Only the parameter that grows loses its type.
interface Level<K, T> { key: K; items: T; below?: Level<K, T[]> }
const level: Level<string, number> = { key: "k", items: 1, below: { key: "l", items: [2] } };
console.log(level.key.length, level.items + 1, level.below?.key.toUpperCase(), level.below?.items.length);
// The same as an object type, and through another interface.
type Deep<T> = { v: T; next: Deep<T[]> | null };
const deep: Deep<number> = { v: 1, next: { v: [2, 3], next: null } };
console.log((deep.next?.v ?? []).reduce((a, b) => a + b, deep.v), deep.v + 1);
interface Left<T> { value: T; right?: Right<T> }
interface Right<U> { label: U; left?: Left<U[]> }
const left: Left<number> = { value: 1, right: { label: 2, left: { value: [3, 4] } } };
console.log(left.value + 1, left.right?.label, left.right?.left?.value.length);
interface Opened<T> { value: T; next?: Opened<T | null> }
const opened: Opened<number> = { value: 1, next: { value: null, next: { value: 3 } } };
console.log(opened.value + 1, opened.next?.value, (opened.next?.next?.value ?? 0) + 1);
// Declared in two parts, and through what it extends.
interface Merged<T> { value: T }
interface Merged<T> { next?: Merged<T[]> }
const merged: Merged<string> = { value: "a", next: { value: ["b", "c"] } };
console.log(merged.value.toUpperCase(), merged.next?.value.length);
interface Base<T> { held?: T }
interface Deeper<T> extends Base<Deeper<T[]>> { own: T }
const deeper: Deeper<number> = { own: 1, held: { own: [2, 3] } };
console.log(deeper.own + 1, deeper.held?.own.length);
