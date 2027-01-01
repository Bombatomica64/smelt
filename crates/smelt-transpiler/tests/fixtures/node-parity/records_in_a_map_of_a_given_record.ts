// `reset` is erased by the missing element that `crosses` hands on, and gets a record that
// holds others in a map.
interface Box<V> { value: V }
interface Page<V> { boxes: Map<string, Box<V>> }
function crosses<A, B>(from: A, into: B[]): void { into.push(from as unknown as B); }
function reset<T, U>(page: Page<T>, items: T[], into: U[]): void { page.boxes.get("k")!.value = items[items.length]!; crosses(items[9]!, into); }
const box: Box<string> = { value: "a" };
const page: Page<string> = { boxes: new Map([["k", box]]) };
reset(page, ["n"], [1]); console.log(box.value === undefined, page.boxes.get("k") === box);
