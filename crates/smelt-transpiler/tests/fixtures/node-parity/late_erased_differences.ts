// A known defect: Node's output is right. Where a generic function read at an instance reaches untyped code from a place
// that can hold several functions, or inside another value, it is still called
// at that instance: a value of another type is converted.
type Loose = (...args: any[]) => any;
type Num = (value: number) => number;
const same = <T>(value: T): T => value;
const call = (fn: Loose): unknown => fn("there");

function chosen(flag: boolean): void {
  const one: Num = same;
  const plain: Loose = flag ? one : (value) => value;
  console.log("one of two", plain("text"), plain(4));
}
chosen(true);

const list: Num[] = [same];
console.log("element", call(list[0]));
const record: { step: Num } = { step: same };
console.log("property", call(record.step));
