// `new Map(entries)` takes the parts of an entry as `map.set(key, value)` does:
// a class instance where the map holds an interface is that instance.
interface Ring { n: number; up?: Ring }
class Link { constructor(public n: number) {} get up(): Ring { return this; } }
class Plain { constructor(public n: number) {} }
const link = new Link(3); const plain = new Plain(4);
const byRing = new Map<Ring, string>([[link, "a"], [plain, "b"]]);
console.log(byRing.size, byRing.get(link), byRing.get(plain), byRing.has(new Plain(4)));
const rings = new Map<string, Ring>([["l", link], ["p", plain]]);
console.log(rings.get("l")!.n, rings.get("l")!.up!.n, rings.get("p")!.n, rings.get("l") === link);
plain.n = 9; console.log(rings.get("p")!.n);
const mixed = new Map<string, Ring | number>([["l", plain], ["n", 5]]); const five = mixed.get("n");
console.log(typeof five === "number" ? five + 1 : "no", mixed.size);
const hinted: Map<Ring, number> = new Map([[plain, 1]]); console.log(hinted.get(plain));
