export {};
// An assertion back to the generic record is the same object.
interface Box<T> { item: T; size: number }
interface Seen<T> { item: T }
const b: Box<number> = { item: 1, size: 2 };
function wide(s: Seen<number>): Box<number> { s.item += 1; return s as Box<number>; }
const back = wide(b);
back.size = 5;
console.log(b.item, b.size, back === b);
