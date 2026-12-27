// The number of an object is the number of its text, in a program that has no
// other text and no value of an unknown type.
class Plain {
  held = 1;
}
function numberOf(given: number[]): number {
  return Number(given);
}
function ofRecord(given: { v: number }): number {
  return +given;
}
function ofMaybe(given: number[] | undefined): number {
  return Number(given);
}
function same<T>(value: T): T {
  return value;
}
console.log(numberOf([]), numberOf([7]), numberOf([1, 2]));
console.log(ofRecord({ v: 3 }), Number(new Plain()), +same([4]));
console.log(ofMaybe([5]), ofMaybe(undefined), Number(numberOf));
