// A missing value handed on where a present one is required: Node hands
// `undefined` on, Smelt throws a TypeError there. A place that has room for the
// absence takes it, and a plain read past the end keeps the empty value.
class P { name = "x"; }
class Holder { p: P; constructor(p: P) { this.p = p; } }
interface Row { p: P; n: number }
interface Loose { p?: P }
const none: P[] = [];
const byName = new Map<string, P>();
const entries: Record<string, P> = {};
const numbers: number[] = [];
const words: string[] = [];
function run(name: string, f: () => unknown): void {
  try { f(); console.log(name, "went on"); } catch (e) { console.log(name, e instanceof TypeError, (e as Error).message); }
}
function takes(p: P): void {}
function takesNumber(n: number): void {}
function takesText(s: string): void {}
function takesOptional(p?: P): void {}
function takesNull(p: P | null | undefined): void {}
function asks(p: P): string { return p ? p.name : "absent"; }
function returnsElement(i: number): P { return none[i]!; }
function returnsCast(i: number): P { return none[i] as P; }
const arrow = (k: string): P => byName.get(k)!;
run("argument element", () => { takes(none[0]!); });
run("argument cast", () => { takes(none[0] as P); });
run("argument map.get", () => { takes(byName.get("z")!); });
run("argument find", () => { takes(none.find((p) => p.name === "z")!); });
run("argument pop", () => { takes(none.pop()!); });
run("argument entry", () => { takes(entries["z"]!); });
run("argument local", () => { const p = none[0]!; takes(p); });
run("return element", () => returnsElement(2).name);
run("return cast", () => returnsCast(2).name);
run("return arrow", () => { arrow("z"); });
run("constructor", () => { new Holder(none[0]!); });
run("field", () => { const h = new Holder(new P()); h.p = byName.get("z")!; });
run("member", () => { const r: Row = { p: none[0]!, n: 1 }; return r.n; });
run("list element", () => { const l: P[] = [none[0]!]; return l.length; });
run("list cast", () => { const l: P[] = [none[0] as P]; return l.length; });
run("list find", () => { const l: P[] = [none.find(() => false)!]; return l.length; });
run("push", () => { const l: P[] = []; l.push(none.pop()!); });
run("map.set", () => { byName.set("a", none[0]!); });
run("number argument", () => { takesNumber(numbers[0]!); });
run("number member", () => { const r: Row = { p: new P(), n: numbers[3]! }; return r.n; });
run("number list", () => { const l: number[] = [numbers[0]!]; return l.length; });
run("text argument", () => { takesText(words[0]!); });
run("text list", () => { const l: string[] = [words[0]!]; return l.length; });
run("optional parameter", () => { takesOptional(none[0]!); });
run("nullable parameter", () => { takesNull(byName.get("z")!); });
run("optional member", () => { const l: Loose = { p: none[0]! }; return l; });
run("list with room", () => { const l: (P | undefined)[] = [none[0]!]; return l.length; });
run("asked parameter", () => { console.log(asks(none[0]!)); });
run("present", () => { takes([new P()][0]!); });
run("plain read", () => { takesNumber(numbers[0]); takesText(words[0]); });
