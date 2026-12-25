// No object here has a converting member of its own: each converts by the
// inherited rule, erased or not.
class Plain { a = 1; }
interface Named { name: string }
const named: Named = { name: "x" };
const values: unknown[] = [new Plain(), named, { a: 1 }, [1, 2], null, 3, "s"];
for (const value of values) console.log(`${value}`, "" + (value as any), Number(value));
console.log(`${new Plain()} ${named}`, "" + named, values.join("|"));
const table: Record<string, number> = {};
table[named as any] = 1;
console.log(Object.keys(table).join());

const failures: unknown[] = [new TypeError("two"), new Error(""), [new RangeError("four")]];
for (const failure of failures) console.log(`${failure}`, "" + failure);
