// A write at any depth of a module constant lands in the one object, for each
// kind of container on the way.
interface Leaf { n: number; list: number[] }
interface Tree { leaf: Leaf; byName: Record<string, Leaf>; rows: Leaf[]; opt?: Leaf }
const tree: Tree = {
  leaf: { n: 1, list: [1] },
  byName: { a: { n: 2, list: [] } },
  rows: [{ n: 3, list: [] }],
  opt: { n: 9, list: [] },
};
const grid: number[][] = [[0, 0], [0, 0]];
const byNumber: Record<number, Record<string, number>> = { 1: { a: 1 } };
const pair: [Leaf, number] = [{ n: 5, list: [] }, 7];
const buckets: Record<string, Record<string, string>> = { o: {} };
const tallies: Record<number, number[]> = { 1: [] };
const loose: Record<string, Tree> = {};
// No other name reaches these points, so they are plain values.
interface Point { x: number; y: number }
const points: Record<string, Point> = { a: { x: 1, y: 1 } };
const shape: { center: Point; corners: Point[] } = { center: { x: 1, y: 1 }, corners: [{ x: 2, y: 2 }] };
function xs(): number[] { return [points["a"]!.x, shape.center.x, shape.corners[0]!.x]; }
function write(): void {
  tree.leaf.n += 10;
  tree.leaf.list.push(2);
  tree.byName["a"]!.n = 20;
  tree.byName["b"] = { n: 21, list: [] };
  tree.rows[0]!.n++;
  tree.rows.push({ n: 4, list: [] });
  tree.opt!.n = 90;
  grid[1]![0] = 5;
  byNumber[1]!["a"] = 11;
  pair[0].n = 50;
  pair[0].list.push(1);
  buckets["o"]!["i"] = "v";
  tallies[1]!.push(4, 5);
  tallies[1]![0]++;
  loose["t"] = tree;
  loose["t"]!.rows[0]!.list.push(8);
  delete loose["t"]!.byName["b"];
  points["a"]!.x = 7;
  shape.center.x += 7;
  shape.corners[0]!.x++;
}
const leaf = tree.leaf;
write();
console.log(tree.leaf.n, leaf.n, leaf.list.length, tree.byName["a"]!.n, tree.byName["b"]?.n);
console.log(tree.rows[0]!.n, tree.rows.length, tree.opt!.n, grid[1]![0], byNumber[1]!["a"]);
console.log(pair[0].n, pair[0].list.length, buckets["o"]!["i"]);
console.log(tallies[1]!.join(), tree.rows[0]!.list.join(), Object.keys(tree.byName).join(), loose["t"] === tree);
console.log(xs().join());
