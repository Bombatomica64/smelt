// A storage with a function value, which the erased carrier does not give back: the record is still shown whole.
type Text = Record<string, string>;
const own: Text = { a: "1" };
const loose: any = own;
const numbers: Record<string, string | number> = own;
const calls: Record<string, string | ((x: number) => number)> = own;
numbers["n"] = 2;
calls["f"] = (x) => x + 1;
loose["z"] = "z";
console.log((calls["f"] as (x: number) => number)(4), numbers["n"], own["z"], calls["a"]);
console.log(JSON.stringify(own), JSON.stringify(numbers), JSON.stringify(loose), Object.keys(loose).join());
console.log(loose.n, loose.z, typeof loose.f, "f" in loose, own);
export {};
