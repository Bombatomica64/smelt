import * as decoy from "./decoy.ts";
import { even, show, Tree } from "./a.ts";
import { odd, shout, Leaf } from "./b.ts";

const leaf = new Leaf();
console.log(even(10), even(7), odd(3), show(), shout("q"), shout(1));
console.log(leaf.attach(new Tree()), leaf.grow().size(), leaf.isTree(new Tree()), leaf.isTree(1));
console.log(decoy.even(1), decoy.twice(1), decoy.NAME, decoy.pick(1), new decoy.Tree().size());
