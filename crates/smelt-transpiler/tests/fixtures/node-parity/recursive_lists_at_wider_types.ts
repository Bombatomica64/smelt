// The records in a list of a record that is seen at a wider type argument are the
// same objects there.
interface Tree<V> { value: V; kids: Tree<V>[] }
function fill(tree: Tree<unknown>): void {
  tree.value = "t";
  for (const kid of tree.kids) { kid.value = "n"; }
}
const kid: Tree<string> = { value: "b", kids: [] };
const tree: Tree<string> = { value: "a", kids: [kid] };
fill(tree);
console.log(tree.value, kid.value, tree.kids[0] === kid);

function deep(at: Tree<unknown>, depth: number): number {
  at.value = `d${depth}`;
  let count = 1;
  for (const one of at.kids) { count += deep(one, depth + 1); }
  return count;
}
const grand: Tree<string> = { value: "c", kids: [] };
kid.kids.push(grand);
console.log(deep(tree, 0), tree.value, kid.value, grand.value, kid.kids[0] === grand);

// The list is one list: put in, moved and taken out at either side.
function add(at: Tree<unknown>): Tree<unknown> {
  const made: Tree<unknown> = { value: "made", kids: [] };
  at.kids.push(made);
  made.value = "later";
  return made;
}
const made = add(tree);
console.log(tree.kids.length, tree.kids[1].value, tree.kids[1] === made, tree.kids[0] === kid);
function turn(at: Tree<unknown>): void { at.kids.reverse(); }
turn(tree);
console.log(tree.kids.map((one) => one.value).join(), tree.kids[1] === kid);
function drop(at: Tree<unknown>): void { at.kids.pop(); }
drop(tree);
console.log(tree.kids.length, tree.kids[0].value);

// A tree that holds itself.
const loop: Tree<string> = { value: "a", kids: [] };
loop.kids.push(loop);
fill(loop);
console.log(loop.value, loop.kids[0] === loop, loop.kids[0].kids.length);

// Rows of a page, and a list that may be absent.
interface Row<V> { items: V[]; more?: Row<V>[] }
function clear(row: Row<unknown>): void {
  row.items.push("z");
  for (const one of row.more ?? []) { one.items.push("y"); }
}
const below: Row<string> = { items: ["b"] };
const row: Row<string> = { items: ["a"], more: [below] };
clear(row);
clear(below);
console.log(row.items.join(), below.items.join(), row.more?.[0] === below);
