// A generic class constructed where the context fixes its instance is built at
// that instance: `new Some(12)` into an `Option<number | string>` slot is a
// `Some<number | string>` holding the `number` arm, not a `Some<number>` that
// has to be retargeted to the slot's type afterwards. The union's only arm of
// the constructed class supplies the type arguments.
class Some<const T> {
  constructor(public value: T) {}
  describe(): string {
    return `Some(${String(this.value)})`;
  }
}
class None {
  describe(): string {
    return "None";
  }
}
type Option<T> = Some<T> | None;

function unwrapOr(option: Option<number | string>, fallback: string): string {
  return option instanceof Some ? String(option.value) : fallback;
}

const slot: { option: Option<number | string> } = { option: new Some(12) };
console.log(slot.option.describe(), unwrapOr(slot.option, "-"));

let other: Option<number | string> = new Some("a");
console.log(other.describe());
other = new None();
console.log(other.describe(), unwrapOr(other, "-"));

const options: Option<number | string>[] = [new Some(1), new None(), new Some("b")];
console.log(options.map((item) => item.describe()).join(" "));
