// A type that grows through several members, used as another instance of itself.
type Tree<T> = { value: T; one?: Tree<T[]>; two?: Tree<[T]>; three?: Tree<Set<T>> };
function value(tree: Tree<number | string>): number | string { return tree.value; }
const numbers: Tree<number> = { value: 1, one: { value: [1, 2] } };
console.log(value(numbers));

// What tuples share is still known.
const pair: [number, number] = [1, 2];
const held = { pair };
held.pair[0] = 5;
console.log(pair[0], held.pair === pair);
function bump(point: [number, number]): void { point[1] += 1; }
bump(pair);
console.log(pair.join());

