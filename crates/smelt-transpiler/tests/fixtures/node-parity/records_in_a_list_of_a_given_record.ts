// `reset` is erased by the missing element that `crosses` hands on, and gets a record that
// holds others in a list.
interface Box<V> { value: V }
interface Page<V> { boxes: Box<V>[]; top?: Box<V> }
function crosses<A, B>(from: A, into: B[]): void { into.push(from as unknown as B); }
function reset<T, U>(page: Page<T>, items: T[], into: U[]): void { for (const box of page.boxes) box.value = items[items.length]!; page.top = page.boxes[0]; crosses(items[9]!, into); }
const box: Box<string> = { value: "a" };
const page: Page<string> = { boxes: [box] };
reset(page, ["n"], [1]); console.log(box.value === undefined, page.top === box, page.boxes[0] === box);
// One that holds its own kind, and lists of lists.
interface Tree<V> { value: V; kids: Tree<V>[]; grid?: V[][] }
function clear<T, U>(tree: Tree<T>, items: T[], into: U[]): number { tree.value = items[items.length]!; for (const kid of tree.kids) kid.value = items[0]!; tree.kids.push({ value: items[0]!, kids: [] }); tree.grid?.[0]?.push(items[0]!); crosses(tree.value, into); return tree.kids.length; }
const tree: Tree<string> = { value: "a", kids: [{ value: "b", kids: [] }], grid: [["g"]] };
console.log(clear(tree, ["n"], [1]), tree.value === undefined, tree.kids.map((kid) => kid.value).join(), tree.kids.length, tree.grid);
const kid = tree.kids[0]!; clear(kid, ["m"], [1]); console.log(kid.kids.length, tree.kids[0]!.kids[0]!.value, tree.kids[0] === kid);
