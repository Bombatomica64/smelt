// A list held in a field, passed to a generic function that lifts `T` and so
// takes the list as `&mut SmeltList<T>`: the binding holding the field's
// struct is declared `mut`, and the callee's push reaches the field. A field
// of a reference class is reached through its shared cell.
function pushVia<T>(items: T[], extra: T): number {
  items.push(extra);
  return items.length;
}
interface Box { items: number[]; name: string }
const box: Box = { items: [1, 2], name: "b" };
pushVia(box.items, 5);
console.log("nested in record", box.items.join(","));
class Bag { items: string[] = ["a"]; }
const bag = new Bag();
pushVia(bag.items, "b");
console.log("nested in class", bag.items.join(","));
class Shared {
  items: number[] = [1];
  add(n: number): void { this.items.push(n); }
}
const shared = new Shared();
const alias = shared;
pushVia(shared.items, 2);
alias.add(3);
console.log("reference class field", shared.items.join(","), alias === shared);
