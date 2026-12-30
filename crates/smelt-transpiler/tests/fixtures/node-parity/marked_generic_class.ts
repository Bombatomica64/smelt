// A property of a generic class that something may write through `any`, looked at in
// an object that is held at other type arguments.
abstract class Parser<V> {
  last?: V;
  abstract tokens: string[] | "*";
  abstract name: string;
  abstract read(text: string): V;
}
class Digits extends Parser<number> {
  tokens: string[] | "*" = ["a", "b"];
  name = "digits";
  read(text: string): number {
    this.last = Number(text);
    return this.last;
  }
}
class Every extends Parser<string> {
  tokens: string[] | "*" = "*";
  name = "every";
  read(text: string): string {
    return `<${text}>`;
  }
}
const digits: Parser<number> = new Digits();
const parsers: Record<string, Parser<any>> = { d: digits, e: new Every() };
function put(target: any, key: string, value: any): void {
  target[key] = value;
}
function clash(parser: Parser<any>, used: string): string {
  const { tokens } = parser;
  if (Array.isArray(tokens)) return `${tokens.includes(used)} ${tokens.length}`;
  if (parser.tokens === "*" && parser.name.length > 2) return `all ${parser.name}`;
  return "none";
}
function state(key: string): void {
  const parser = parsers[key];
  if (parser) console.log(clash(parser, "a"), parser.name.length, parser.read("7"), parser.last);
}
state("d");
state("e");
put(parsers.d, "tokens", "*");
put(parsers.e, "name", "all");
state("d");
state("e");
put(parsers.e, "tokens", ["a"]);
state("e");

// A value the property's type does not have belongs to the object, whichever handle it
// is asked through, and ends when either handle writes the property.
interface Range {
  from: number;
}
class Holder<V> {
  value: V;
  label: string;
  range: Range = { from: 1 };
  note?: string;
  constructor(value: V, label: string) {
    this.value = value;
    this.label = label;
  }
}
class Counted extends Holder<number> {}
class Named extends Holder<string> {}
const narrow: Holder<number> = new Counted(1, "one");
const wides: Holder<unknown>[] = [narrow, new Named("t", "two")];
const wide = wides[0];
function shown(holder: Holder<unknown>): string {
  return `${holder.label} ${JSON.stringify(holder)} ${"note" in holder}`;
}
put(wide, "label", 5);
console.log(shown(wide), `${narrow.label}`, shown(wides[1]));
wide.label = "again";
console.log(narrow.label.length, wide.label.length, shown(wide));
put(narrow, "label", true);
console.log(shown(wide), typeof wide.label, wide.label === narrow.label);
narrow.label = "last";
console.log(wide.label.length, shown(wide));
put(wide, "note", 6);
console.log(shown(wide), `${wide.note}`, "note" in narrow);
delete wide.note;
console.log(shown(wide), narrow.note, "note" in narrow);
put(narrow, "range", { from: 3, extra: 1 });
console.log(wide.range.from, narrow.range.from, JSON.stringify(wide));
wide.range = { from: 4 };
console.log(narrow.range.from, wide.range === narrow.range);
wide.value = 8;
console.log(narrow.value + 1);
