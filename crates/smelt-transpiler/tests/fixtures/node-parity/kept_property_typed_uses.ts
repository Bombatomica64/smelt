// On purpose not what Node prints: each use needs the declared type, which the value held does not have.
interface Mixed { [key: string]: number | string | undefined; count: number }
interface Own { count: number; tag: string }
interface Wide { count: number | string; tag: string | number[] }
function key(name: string): string { return name; }
function attempt(name: string, run: () => unknown): void {
  try { console.log(name, run()); } catch (error) { console.log(name, error instanceof TypeError ? error.message : "other"); }
}
function half(value: number): number { return value / 2; }
function spoil(object: Wide): void { object.count = "six"; object.tag = [1, 2]; }
const mixed: Mixed = { count: 1 };
mixed[key("count")] = "five";
attempt("arithmetic", () => mixed.count * 2);
attempt("local", () => { const n: number = mixed.count; return n; });
attempt("argument", () => half(mixed.count));
attempt("list", () => { const list: number[] = [mixed.count]; return list.length; });
attempt("any use", () => mixed.count);
delete mixed[key("count")];
attempt("deleted", () => mixed.count + 1);
attempt("any use", () => mixed.count);
mixed.count = 4;
attempt("written again", () => mixed.count + 1);
const own: Own = { count: 1, tag: "a" };
spoil(own);
attempt("plain", () => own.count - 1);
attempt("length", () => own.tag.length);
attempt("narrower", () => { const wide: number | boolean = own.count; return wide; });
attempt("any use", () => own.count);
