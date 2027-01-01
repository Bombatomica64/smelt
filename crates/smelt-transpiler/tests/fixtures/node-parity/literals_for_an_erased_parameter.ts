interface Box<V> { value: V }
interface Two<A, B> { a: A; b: B; more?: Box<A> }
function crosses<A, B>(from: A, into: B[]): void { into.push(from as unknown as B); }
function clear<T, U>(box: Box<T>, items: T[], into: U[]): string { box.value = items[items.length]!; crosses(box.value, into); return into.map((x) => (x === undefined ? "absent" : "there")).join(); }
console.log(clear({ value: "a" }, ["a"], ["b"]), clear({ value: 1 }, [1], [2]));
// A literal inside the literal, and one parameter of two.
console.log(clear({ value: { value: "in" } }, [{ value: "in" }], ["b"]));
function two<T, U>(both: Two<T, U>, items: T[], into: U[]): string { both.a = items[items.length]!; crosses(both.a, into); return `${both.b} ${both.more ? "more" : "none"} ${into.length}`; }
console.log(two({ a: "s", b: 1 }, ["s"], [1]), two({ a: "s", b: 2, more: { value: "m" } }, ["s"], [1]));
// In a function and in a closure, and once in a loop.
const run = (n: number): string => clear({ value: n }, [n], ["b"]);
console.log(run(1), [1, 2].map((n) => clear({ value: n }, [n], [n])).join("|"));
for (const n of [1, 2]) console.log(clear({ value: `${n}` }, ["x"], [n]));
// A generic function keeps the literal's type.
function read<T>(box: Box<T>): T { return box.value; }
console.log(read({ value: 3 }) + 1, read({ value: "t" }).length);
// A record that holds others in a list: nobody else has the literal.
interface Page<V> { boxes: Box<V>[] }
function wipe<T, U>(page: Page<T>, items: T[], into: U[]): string { for (const box of page.boxes) box.value = items[items.length]!; crosses(items[9]!, into); return page.boxes.map((box) => (box.value === undefined ? "absent" : "there")).join(); }
console.log(wipe({ boxes: [{ value: "a" }, { value: "b" }] }, ["a"], ["b"]));
