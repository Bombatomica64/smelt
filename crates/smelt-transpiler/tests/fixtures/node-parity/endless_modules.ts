import { Tree } from "./other.ts";
import type { Right } from "./other.ts";
export interface Left<T> { value: T; right?: Right<T> }
const left: Left<number> = { value: 1, right: { label: 2, left: { value: [3, 4] } } };
console.log(left.value + 1, left.right?.left?.value.length);
const tree = new Tree("a", new Tree<[string, string]>(["b", "c"]));
console.log(tree.value.length, tree.under?.value[1]);
