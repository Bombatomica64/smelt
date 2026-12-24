// A generic function whose parameter is a union written with its own `T`, called with a
// value of one arm: the write reaches the caller's object, at any number of calls.
interface Box<T> { v: T }
function set<T>(o: Box<T> | Record<string, T>, next: T): void { o.v = next; }
const box: Box<number> = { v: 1 };
set(box, 7);
set(box, 7);
console.log(box.v);
const dict: Record<string, number> = { v: 1, w: 2 };
set(dict, 8);
console.log(dict.v, dict.w);
const text: Box<string> = { v: "a" };
set(text, "b");
console.log(text.v);
function take<T>(o: Box<T> | T[], other: T): T {
  if (Array.isArray(o)) {
    o.push(other);
    return o.length > 1 ? o[0]! : other;
  }
  o.v = other;
  return o.v;
}
const numbers = [4, 5];
console.log(take(numbers, 6), numbers.join(), take(box, 9), box.v);
const words: string[] = ["x"];
console.log(take(words, "y"), words.join(), take(text, "z"), text.v);
