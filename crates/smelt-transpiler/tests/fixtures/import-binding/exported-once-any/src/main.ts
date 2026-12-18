import { callCount, readHere } from "./kinds.ts";
import { oneMade, oneValues, readOne } from "./one.ts";
import { readTwo, twoMade, twoValues } from "./two.ts";
console.log("here", readHere(), "calls", callCount());
console.log("one", readOne(), "calls", callCount());
console.log("two", readTwo(), readTwo(), "calls", callCount());
const first = oneValues();
const second = twoValues();
console.log("same", first.every((value, index) => value === second[index]), oneMade() === twoMade(), "calls", callCount());
