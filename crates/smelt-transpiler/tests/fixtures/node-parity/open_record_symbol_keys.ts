const tag: unique symbol = Symbol("tag"); const other = Symbol("other");
interface Bag { [k: symbol]: number; [tag]: number; name: string }
const b: Bag = { [tag]: 1, name: "n" };
b[other] = 5; b[tag] += 1;
console.log(b[tag], b[other], b.name, Object.keys(b).join(), Object.getOwnPropertySymbols(b).length);
