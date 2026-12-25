// A format string written in the call: every directive with every kind of argument.
class Named { x = 1; toString() { return "named!"; } }
class Plain { x = 1; inner = { deep: { deeper: 1 } }; }
class Worth { valueOf() { return 7; } }
class Json { toJSON() { return { j: 1 }; } }
interface Point { x: number; y?: number; }

const text: string = "42px";
const count: number = 1.5;
const none: number | undefined = undefined;
const nil: string | null = null;
const word: string | null = "w";
const big = 12n;
const sym = Symbol("q");
const nested = { a: 1, b: { c: { d: { e: { f: 1 } } } } };
const list = [1, 2, 3];
const point: Point = { x: 1 };
const either: string | number = Math.random() > 2 ? "s" : -0;
const raw: unknown = { k: [1, "x"] };

console.log("%s|%s|%s|%s|%s", text, count, none, nil, word);
console.log("%s %s %s %s", big, sym, true, -0);
console.log("%s %s", new Named(), new Plain());
console.log("%s %s %s %s", nested, list, point, raw);
console.log("%s %s", new Map([["a", { b: 1 }]]), new Set([1]));
console.log("%s", [1, [2, [3, [4]]]]);
console.log("%s", either, either);
console.log("%d %d %d %d %d", count, text, "42", big, nested);
console.log("%d %d %d %d %d", true, none, nil, sym, new Worth());
console.log("%d %i %f", -0, -0.5, "-0");
console.log("%i %i %i %i %i", 42.9, "42.9px", big, nested, sym);
console.log("%f %f %f %f", "1.5x", nested, big, 1e21);
console.log("%i %i %d", new Worth(), list, either);
console.log("%j %j %j %j", nested, list, "q\"uote", new Json());
console.log("%j %j %j", none, nil, count);
console.log("%O|%O|%O|%O", "it's", nested, list, count);
console.log("%o|%o|%o", "a", count, nested);
console.log("%o %o", list, [["a", { b: { c: { d: { e: { f: 1 } } } } }]]);
console.log("%c styled %s", "color: red", "x");
console.log("%c", "only");
// What is no directive, and what is left over.
console.log("%s", "a", "b", { x: "y" });
console.log("%s %s %x", 1);
console.log("100%", 1);
console.log("50% of", 3, "%s");
console.log("%%", 1);
console.log("%%");
console.log("%s %%");
console.log("%s");
console.log("%x %s", 1, 2);
console.log("a%");
console.log("%%s", 1);
console.log("%s%s", "a", "b");
console.log("%s%%", 5);
console.log(1, "%s", 2);
console.log("%s", "it's %s", 3);
console.info("%s", "info");
console.debug("%d", "7");

// The arguments are evaluated in order before the first is converted.
const seen: string[] = [];
class Loud { constructor(readonly name: string) { seen.push("new " + name); } toString() { seen.push("text " + this.name); return this.name; } }
console.log("%s %s", new Loud("a"), new Loud("b"), new Loud("c").name);
console.log(seen.join());
let step = 0;
const next = () => { step += 1; return step; };
console.log("%s-%s", next(), next(), next());
const counted = () => { let own = 3; console.log("%s %s", own, own++, own); };
counted();
