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
