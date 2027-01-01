// An object seen through an interface whose members are `any`: each list, map and set in
// it is the one it holds, and a write is seen on both sides.
const holder = {
  left: 1,
  right: "two",
  items: [1, "x"],
  map: new Map([["a", 1]]),
  set: new Set([1]),
  record: { x: 1 } as Record<string, number>,
  nested: { deep: [1] },
  optional: [1] as number[] | undefined,
};
interface Open {
  left: number;
  right: any;
  items: any;
  map: any;
  set: any;
  record: any;
  nested: any;
  optional: any;
}
function opened(): Open {
  return holder;
}
const open = opened();
open.left = 7;
open.right = 5;
open.items.push(9);
open.map.set("b", 2);
open.set.add(2);
open.record.y = 2;
open.nested.deep.push(2);
open.optional.push(2);
console.log(opened() === open, holder.left, holder.right, holder.items);
console.log(holder.map.size, holder.set.size, Object.keys(holder.record), holder.nested.deep, holder.optional);
console.log(open.map === open.map, open.optional === open.optional);
