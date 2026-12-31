// A generic instance that an untyped name hands on as an instance of another type:
// what is written at that type is what every name of it reads.
class Holder<T> {
  value: T;
  constructor(value: T) { this.value = value; }
}
const narrow = new Holder<number>(1);
const a: any = narrow;
const s: Holder<string> = a;
s.value = "x";
console.log(narrow.value);
console.log(s.value, a.value);
const other = new Holder<number>(2);
const back = other as unknown as Holder<string>;
back.value = "y";
console.log(other.value, back.value);
type Mode = "on" | "off";
const mode = new Holder<Mode>("on");
const text = mode as unknown as Holder<string>;
text.value = "half";
console.log(mode.value, text.value, mode.value === text.value);
