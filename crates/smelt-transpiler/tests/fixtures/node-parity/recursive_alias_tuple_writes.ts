// Writes into the tuple of an alias that comes back to itself: each name of it sees them.
type Link = [number, Link] | null;
const tail: Link = [2, null];
const head: Link = [1, tail];
tail[0] = 20;
tail[1] = [3, null];
console.log(head, head[1] === tail);

type Pair = number | [Pair, Pair];
const leaf: Pair = [1, 2];
const whole: Pair = [leaf, leaf];
function grow(pair: Pair): void {
  if (typeof pair === "number") return;
  pair[1] = [pair[1], 7];
}
grow(leaf);
console.log(JSON.stringify(whole), whole[0] === whole[1]);

type Tree = [name: string, kids: Tree[]];
const root: Tree = ["root", []];
const under = (tree: Tree, name: string): Tree => {
  const kid: Tree = [name, []];
  tree[1].push(kid);
  return kid;
};
const branch = under(root, "a");
under(branch, "b");
branch[0] = "c";
[branch[0], root[0]] = [root[0], branch[0]];
console.log(JSON.stringify(root), root[1][0] === branch);
