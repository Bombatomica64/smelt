// `reset` is erased by the missing element that `crosses` hands on, and gets a record that
// holds others in a list.
interface Box<V> { value: V }
interface Page<V> { boxes: Box<V>[]; top?: Box<V> }
function crosses<A, B>(from: A, into: B[]): void { into.push(from as unknown as B); }
function reset<T, U>(page: Page<T>, items: T[], into: U[]): void { for (const box of page.boxes) box.value = items[items.length]!; page.top = page.boxes[0]; crosses(items[9]!, into); }
const box: Box<string> = { value: "a" };
const page: Page<string> = { boxes: [box] };
reset(page, ["n"], [1]); console.log(box.value === undefined, page.top === box, page.boxes[0] === box);
