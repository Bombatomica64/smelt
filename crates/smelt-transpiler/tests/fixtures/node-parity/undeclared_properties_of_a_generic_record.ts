export {};
interface Box<T> { value: T }
interface Pair<A, B> { left: A; right: B; note?: string }

const a = { value: 1, extra: "x" } as Box<number>;
console.log(JSON.stringify(a), Object.keys(a).join(), "extra" in a);
console.log(a);
a.value += 1;
console.log(a.value.toFixed(1), JSON.stringify({ ...a }));

// Two instances of one record: what one owns says nothing of the other.
const b: Box<string> = { value: "s" };
console.log(JSON.stringify(b), Object.keys(b).join());

// Held in places, and as an argument of the type of another record.
const p = { left: { value: 2, deep: true } as Box<number>, right: ["r"], more: 3 } as Pair<Box<number>, string[]>;
console.log(JSON.stringify(p), p.left.value + 1, p.right.length);
const list = [{ value: 3, tag: "t" } as Box<number>];
console.log(JSON.stringify(list));

// Built and copied inside a generic function.
function boxed<T>(value: T): Box<T> { return { value, made: "here" } as Box<T>; }
const made = boxed(5);
console.log(JSON.stringify(made), made.value * 2);
function copied<T>(box: Box<T>): Box<T> { return { ...box }; }
console.log(JSON.stringify(copied(a)), JSON.stringify(copied(b)));

// An object `JSON.parse` gives is the same.
const read = JSON.parse('{"value":7,"extra":[1]}') as Box<number>;
console.log(JSON.stringify(read), read.value + 1);
