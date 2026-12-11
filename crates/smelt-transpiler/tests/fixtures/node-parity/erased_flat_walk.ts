// `flat` over erased arrays (`unknown[]`, `any`): JavaScript's
// FlattenIntoArray, walked in place. Every depth (0, 1, 2, Infinity, a
// negative one, a fractional one), nested empty arrays, primitives that are
// not flattened (a string), a nested array shared by several slots, a typed
// list inside an erased array, and the result being a NEW array that later
// writes to the source do not reach.
function show(label: string, value: unknown): void {
  console.log(label, JSON.stringify(value));
}

const leaf: unknown[] = [3, [4, [5, [6]]]];
const data: unknown[] = [1, "ab", [2, leaf], [], [null, true, [[]]], leaf];
show("depth 0:", data.flat(0));
show("depth 1:", data.flat());
show("depth 2:", data.flat(2));
show("depth inf:", data.flat(Infinity));
show("depth -1:", data.flat(-1));
show("depth 1.7:", data.flat(1.7));
console.log("lengths:", data.flat().length, data.flat(2).length, data.flat(Infinity).length);

const once = data.flat();
once.push("tail");
leaf.push(7);
show("result after writes:", once);
show("source after writes:", data);
show("flattened again:", data.flat(Infinity));

const nums: number[] = [10, 20];
const holder: unknown[] = [nums, [nums], 0];
nums.push(30);
show("typed inside:", holder.flat(2));

const shared: unknown[] = [8, 9];
const twice: unknown[] = [shared, shared, [shared]];
show("shared:", twice.flat(2));

const loose: any = [[1, [2]], "x", [[[3]]]];
show("any depth 1:", loose.flat());
show("any depth inf:", loose.flat(Infinity));
