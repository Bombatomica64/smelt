// A constant's literal is folded into its readers only while nothing can
// change it.
interface Leaf { n: number }
interface Conf { width: number; name: string; leaf: Leaf }
interface Loose { width?: number; leaf: Leaf }
const conf: Conf = { width: 3, name: "c", leaf: { n: 1 } };
const bumped: Conf = { width: 3, name: "b", leaf: { n: 1 } };
const assigned: Conf = { width: 3, name: "a", leaf: { n: 1 } };
const aliased: Conf = { width: 3, name: "l", leaf: { n: 1 } };
const passed: Conf = { width: 3, name: "p", leaf: { n: 1 } };
const listed: Conf = { width: 3, name: "i", leaf: { n: 1 } };
const removed: Loose = { width: 3, leaf: { n: 1 } };
const all: Conf[] = [listed];

function unchanged(): string { return conf.name + conf.width; }
function widths(): string {
  return [bumped.width, assigned.width, aliased.width, passed.width, listed.width, removed.width].join();
}
function leaves(): Leaf[] {
  return [conf.leaf, bumped.leaf, assigned.leaf, aliased.leaf, passed.leaf, listed.leaf, removed.leaf];
}
function grow(target: Conf): void { target.width = 8; }

console.log(unchanged(), widths());
bumped.width++;
Object.assign(assigned, { width: 5 });
const alias = aliased;
alias.width = 6;
grow(passed);
all[0]!.width = 9;
delete removed.width;
for (const leaf of leaves()) leaf.n += 1;
console.log(unchanged(), widths());
console.log(conf.leaf.n, bumped.leaf.n, assigned.leaf.n, aliased.leaf.n, passed.leaf.n, listed.leaf.n, removed.leaf.n);
console.log(leaves().indexOf(passed.leaf), leaves()[0] === conf.leaf);
