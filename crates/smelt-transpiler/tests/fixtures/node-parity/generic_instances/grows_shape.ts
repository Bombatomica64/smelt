type Tree<T> = { value: T; kids: Tree<T>[] };

function nest<T>(tree: Tree<T>, depth: number): number {
  if (depth === 0) {
    return tree.kids.length;
  }
  return nest<Tree<T>>({ value: tree, kids: [] }, depth - 1) + 1;
}

function pairUp<T>(value: T, depth: number): number {
  return depth === 0 ? 0 : 1 + pairUp<{ left: T; right: T }>({ left: value, right: value }, depth - 1);
}

console.log(nest({ value: 3, kids: [] }, 3));
console.log(nest({ value: "a", kids: [{ value: "b", kids: [] }] }, 0));
console.log(pairUp("x", 4), pairUp(1, 2));
