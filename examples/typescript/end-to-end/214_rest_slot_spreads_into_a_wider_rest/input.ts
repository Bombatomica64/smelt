// A callable with a wider rest list stored where a narrower rest is declared: the
// adapter hands the declared list on element by element.
interface Callable {
  (label: string, ...values: number[]): string;
}
type Later = (label: string, first: number, ...values: number[]) => string;

const impl = (label: string, ...values: (number | string)[]): string =>
  label + ":" + values.length + "[" + values.map((v) => typeof v + "=" + v).join(",") + "]";

class Box {
  call: Callable;
  later: Later;
  constructor() {
    this.call = impl;
    this.later = impl;
  }
}
const box = new Box();
console.log(box.call("zero"));
console.log(box.call("one", 1));
console.log(box.call("three", 1, 2, 3));
console.log(box.later("later1", 1));
console.log(box.later("later3", 1, 2, 3));
const record: Record<string, Callable> = { k: impl };
const fromRecord: Callable = record.k;
console.log(fromRecord("rec", 4, 5, 6));
