// Every way to read an object inside a module constant hands out that object.
interface Opt { week: number }
interface Loc { options: Opt; name: string; days: Opt[] }
const de: Loc = { options: { week: 1 }, name: "de", days: [{ week: 5 }, { week: 6 }] };
const table: Record<string, Opt> = { a: { week: 7 }, b: { week: 8 } };
function viaDestructure(): Opt { const { options } = de; return options; }
function viaSpread(): Loc { return { ...de }; }
function viaLoop(): Opt { for (const day of de.days) { return day; } return { week: 0 }; }
function viaListSpread(): Opt[] { return [...de.days]; }
function viaFind(): Opt | undefined { return de.days.find((d) => d.week === 6); }
function viaKey(key: string): Opt { return table[key]!; }
class Holder { opt: Opt = de.options; get(): Opt { return de.options; } static of(): Opt { return de.options; } }
const arrow = (): Opt => de.options;
const h = new Holder();
console.log(viaDestructure() === de.options, viaSpread().options === de.options, viaSpread() === viaSpread());
console.log(viaLoop() === de.days[0], viaListSpread()[1] === de.days[1], viaListSpread() === de.days);
console.log(viaFind() === de.days[1], viaKey("b") === table["b"], viaKey("a") === viaKey("b"));
console.log(h.opt === arrow(), h.get() === Holder.of(), de.days.indexOf(viaLoop()), de.days.includes(viaKey("a")));
const seen = new Set<Opt>([de.options]);
const names = new Map<Opt, string>([[de.days[0]!, "first"]]);
function lookup(): string { return `${seen.has(de.options)} ${names.get(viaLoop())} ${seen.has(de.days[0]!)}`; }
console.log(lookup());
viaFind()!.week = 60;
viaDestructure().week += 1;
console.log(de.days[1]!.week, de.options.week, viaSpread().options.week, de.name);

// A list held by a `Map` constant is one list for every reader.
const groups = new Map<string, number[]>([["g", [1]]]);
function extend(): void { groups.get("g")!.push(2); }
extend();
console.log(groups.get("g")!.length, groups.get("g") === groups.get("g"));
