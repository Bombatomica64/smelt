class Box<T> { held: T; constructor(held: T) { this.held = held; } }
interface Slot<T> { held: T; note?: string }
function put<T>(box: Box<T>, value: T) { box.held = value; }
function fill<T>(slot: Slot<T>, value: T) { slot.held = value; }
const text = new Box<string>("a"), count = new Box<number>(1), maybe = new Box<number | null>(1);
put(text, "b"); put(count, 2); put(maybe, null);
console.log(text.held.toUpperCase(), count.held + 1, maybe.held);
const word: Slot<string> = { held: "x" }, size: Slot<number> = { held: 1, note: "n" };
fill(word, "y"); fill(size, 5);
console.log(word.held.length, word.held, size.held + 1, size.note);
