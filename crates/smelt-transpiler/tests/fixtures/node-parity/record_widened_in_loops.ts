// A record widened while it is iterated.
type Wide = Record<string, string | number>;
const f = (x: Wide, key: string): void => { x[key + "2"] = 2; };
const own: Record<string, string> = { a: "1", b: "2" };
let keys = "";
for (const k in own) { f(own, k); keys += k; }
console.log(keys, JSON.stringify(own));
const second: Record<string, string> = { a: "1", b: "2" };
Object.entries(second).forEach(([key, value]) => { f(second, key + value); });
console.log(JSON.stringify(second));
const third: Record<string, string> = { a: "1", b: "2", c: "3" };
const read: string[] = [];
for (const [key, value] of Object.entries(third)) { const wide: Wide = third; wide["z"] = 1; delete wide[key]; read.push(value); }
console.log(read.join(), JSON.stringify(third));
const fifth: Record<string, string> = { a: "1", b: "2" };
console.log(Object.keys(fifth).map((key) => { f(fifth, key); return fifth[key]; }).join(), Object.values(fifth as Wide).join());
const sixth: Record<string, string> = { a: "1", b: "2" };
console.log(Object.values(sixth).map((value) => { f(sixth, value); return value; }).join(), JSON.stringify(sixth));
export {};
