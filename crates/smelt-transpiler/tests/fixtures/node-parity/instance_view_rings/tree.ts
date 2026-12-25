// Records without a ring, seen at an interface: lists of children included.
interface Item { name: string; kids: Item[]; up?: Item }
class Leaf { kids: Leaf[] = []; up?: Leaf; constructor(public name: string) {} }
const root = new Leaf("root");
root.kids = [new Leaf("a"), new Leaf("b")];
const item: Item = root;
let names = "";
for (const kid of item.kids) names += kid.name;
console.log(names, item.kids.length, item.kids[1].name);
export {};
