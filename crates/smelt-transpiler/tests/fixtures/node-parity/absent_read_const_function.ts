// A `const` holding an arrow or a function expression cannot be reassigned,
// so a call of it is followed like a call of a function declaration, also
// through an import.
import { setLevel, getLevel } from "./state.ts";

let total: number;
const set = (value: number): void => {
  total = value;
};
const setTwice = function (value: number): void {
  set(value * 2);
};
function get(): number {
  return total;
}

set(7);
console.log(get());
setTwice(4);
console.log(get());
setLevel(5);
console.log(getLevel());
