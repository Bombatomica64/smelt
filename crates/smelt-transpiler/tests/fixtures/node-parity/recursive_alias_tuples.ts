// Aliases that come back to themselves through a tuple, with a union and without one.
type Pair = number | [Pair, Pair];
const size = (p: Pair): number => (typeof p === "number" ? p : size(p[0]) + size(p[1]));
const mirrored = (p: Pair): Pair => (typeof p === "number" ? p : [mirrored(p[1]), mirrored(p[0])]);
const knot: Pair = [1, [[2, 3], 4]];
console.log(size(knot), JSON.stringify(mirrored(knot)), knot);

type Link = [number, Link] | null;
function length(link: Link): number {
  let n = 0;
  while (link !== null) {
    n += link[0];
    link = link[1];
  }
  return n;
}
let chain: Link = null;
for (let i = 0; i < 20; i++) chain = [i, chain];
console.log(length([1, [2, [3, null]]]), length(null), length(chain));

type L = L[];
const count = (l: L): number => l.reduce((n, i) => n + count(i), 1);
const nest: L = [[], [[]]];
nest.push([]);
console.log(count(nest), nest.length, nest);

type Tree = [number, Tree[]];
const total = (t: Tree): number => t[1].reduce((n, i) => n + total(i), t[0]);
const oak: Tree = [1, [[2, []], [3, [[4, []]]]]];
oak[1].push([9, []]);
const [root, kids] = oak;
console.log(total(oak), root, kids.length, kids.map((kid) => kid[0]));

type Left = [string, Right] | number;
type Right = [Left, Left] | null;
const sum = (left: Left): number => {
  if (typeof left === "number") return left;
  const right = left[1];
  return right === null ? 0 : sum(right[0]) + sum(right[1]);
};
console.log(sum(["a", [1, ["b", [2, 3]]]]), sum(["c", null]));

export const widest = (t: Tree): number => Math.max(t[1].length, ...t[1].map(widest));
export const first = (l: Link): number => (l ? l[0] : -1);
console.log(widest(oak), first(chain), first(null));
