// A property nobody gives the object: the view has no such field to ask for, and
// a program without erased values carries nothing for it.
interface Named { name: string; rank: number }
interface Labeled { name: string; size?: number }
let kept: Labeled = { name: "none" };
function keep(item: Labeled): void { kept = item; }
const named: Named = { name: "a", rank: 1 };
keep(named);
named.name = "b";
console.log(kept.name, kept.size ?? "no size", kept === named);
kept.name = "c";
console.log(named.name, named.rank);
const full = { name: "f", rank: 2, size: 3 };
const through: Named = full;
keep(through);
full.size = 4;
console.log(kept.size, kept === full);
