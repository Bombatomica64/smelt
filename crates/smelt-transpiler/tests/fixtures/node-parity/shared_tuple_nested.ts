// A tuple further inside than a path names its steps, written through what holds it.
const pair: [number, number] = [1, 2];
const rows: any = [[[[[pair]]]]];
rows[0][0][0][0][0][0] = 9;
console.log(pair[0], pair.join());

const kept: [number, number, number] = [1, 2, 3];
const holder: any = { a: { b: { c: { d: { e: kept } } } } };
const middle: any = holder.a.b;
const near: any = middle.c.d;
near.e[1] = 20;
console.log(kept.join());

type Deep = { v: { v: { v: { v: { v: { v: [string, string] } } } } } };
const names: [string, string] = ["ada", "bob"];
const deep: Deep = { v: { v: { v: { v: { v: { v: names } } } } } };
const views: { v: { v: { v: { v: { v: { v: string[] } } } } } } = deep;
views.v.v.v.v.v.v.push("eve");
console.log(names.length, names.join());

type Tree = [value: number, children: Tree[]];
const leaf: Tree = [4, []];
const tree: Tree = [1, [[2, [[3, [leaf]]]]]];
let at: Tree = tree;
while (at[1].length > 0) at = at[1][0];
at[0] = 40;
console.log(leaf[0], JSON.stringify(tree));

const read: [boolean, boolean] = [true, false];
const holds: any = [[[[[read]]]]];
holds[0] = [];
console.log(read[0], read[1], holds.length);
