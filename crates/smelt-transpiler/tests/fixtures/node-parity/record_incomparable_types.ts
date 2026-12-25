// One record read at types of which none has the values of the others.
type Text = Record<string, string>;
type Numbers = Record<string, string | number>;
type Flags = Record<string, string | boolean>;
type Lists = Record<string, string | string[]>;
const setNumber = (r: Numbers): Numbers => { r["n"] = 1; return r; };
const setFlag = (r: Flags): Flags => { r["b"] = true; return r; };
const own: Text = { a: "1" };
setNumber(own);
console.log(JSON.stringify(setFlag(own)));
// Every name reads what the others wrote, and an `any` name too.
const text: Text = { a: "1" };
const loose: any = text;
const numbers: Numbers = text;
const flags: Flags = text;
const lists: Lists = text;
numbers["n"] = 2; flags["b"] = false; lists["l"] = ["x"]; text["t"] = "t"; loose["z"] = "z";
(lists["l"] as string[]).push("y");
console.log(text["t"], numbers["n"], numbers["t"], flags["b"], flags["a"], lists["l"], lists["z"]);
console.log(loose.n, loose.b, loose.l, loose.t, Object.keys(text).join(), Object.keys(flags).length, "l" in numbers);
console.log(JSON.stringify(text), JSON.stringify(numbers), JSON.stringify(flags), JSON.stringify(lists), JSON.stringify(loose));
console.log(text, flags);
delete flags["n"]; delete text["l"];
console.log("n" in numbers, "l" in lists, Object.keys(loose).join());
// Widened from a narrow name of a record that was built wide.
const built: Numbers = { a: "1", n: 5 };
const narrow = built as Text;
const other: Flags = narrow;
other["b"] = true;
console.log(built["n"], other["b"], JSON.stringify(built), JSON.stringify(narrow));
// Absences are values too.
const maybe: Record<string, string | undefined> = narrow;
const nulls: Record<string, string | null> = narrow;
maybe["u"] = undefined; nulls["nil"] = null;
console.log("u" in narrow, nulls["nil"], maybe["u"], JSON.stringify(built));
export {};
