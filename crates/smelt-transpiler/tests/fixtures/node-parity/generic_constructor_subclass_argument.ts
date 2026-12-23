// A class parameter the arguments of `new` do not spell: a subclass of
// `Parser<number>` handed over as a `Parser<T>` enters the instance `new`
// builds, as the same object.
type Result<T> = { value: T };
abstract class Parser<T> { abstract parse(input: string): Result<T>; }
class ForwardingParser<T> extends Parser<T> {
  delegate: Parser<T>;
  constructor(delegate: Parser<T>) { super(); this.delegate = delegate; }
  parse(input: string): Result<T> { return this.delegate.parse(input); }
}
class YearParser extends Parser<number> {
  parse(input: string): Result<number> { return { value: input.length + 2000 }; }
}
class Many<T> {
  all: Parser<T>[];
  first: Parser<T> | undefined;
  constructor(all: Parser<T>[], first?: Parser<T>) { this.all = all; this.first = first; }
}
const inner = new YearParser();
const fwd = new ForwardingParser(inner);
const parser: Parser<any> = fwd;
console.log(parser.parse("abc").value, parser === fwd, fwd.delegate === inner, fwd.parse("x").value.toFixed(1));
const many = new Many([inner], inner);
console.log(many.all[0]!.parse("abc").value, many.first === inner, many.first!.parse("a").value.toFixed(2));
const only = new Many<number>([], inner);
console.log(only.all.length, only.first === inner);
class Noted<T> {
  parser: Parser<T>;
  note: (value: T) => string;
  constructor(parser: Parser<T>, note: (value: T) => string) { this.parser = parser; this.note = note; }
  read(input: string): string { return this.note(this.parser.parse(input).value); }
}
console.log(new Noted(inner, (value) => value.toFixed(3)).read("ab"));
type Named<T> = { parser: Parser<T>; label: (value: T) => string };
function named<T>(parser: Parser<T>, label: (value: T) => string): Named<T> { return { parser, label }; }
const one = named<number>(inner, (value) => "n" + value.toFixed(1));
const same = one;
console.log(same.label(same.parser.parse("abc").value), same.parser === inner);
