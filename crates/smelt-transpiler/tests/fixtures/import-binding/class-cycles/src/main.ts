import { treeReport, Tree } from "./a.ts";
import { describe, Leaf } from "./b.ts";
import { Birch, Fern } from "./c.ts";

console.log(treeReport());
console.log(describe());
console.log(new Leaf(new Tree()).tree.v, Tree.count);
console.log(Birch.kind, Birch.label, Birch.make() instanceof Tree, Birch.count, Fern.kind, new Fern(new Birch()).tree instanceof Birch);
