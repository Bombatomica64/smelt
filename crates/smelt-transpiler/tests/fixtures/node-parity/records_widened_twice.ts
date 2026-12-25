// A widened twice, each step also held as `any`.
type A = Record<string, string>;
type B = Record<string, string | number>;
type C = Record<string, string | number | string[]>;
const a: A = { s: "s" };
const anyA: any = a;
const b: B = a;
const anyB: any = b;
const c: C = b;
const anyC: any = c;
const show = (at: string): void => console.log(at, JSON.stringify(a), JSON.stringify(b), JSON.stringify(c), JSON.stringify(anyA), JSON.stringify(anyB), JSON.stringify(anyC));
a["a"] = "a"; show("a");
b["b"] = 2; show("b");
c["c"] = ["c"]; show("c");
anyA["x"] = "x"; show("any a");
anyB["y"] = 3; show("any b");
anyC["z"] = ["z"]; show("any c");
(c["c"] as string[]).push("d"); show("push");
delete a["s"]; delete anyB["a"]; show("delete");
console.log(Object.keys(a).join(), "c" in a, a["x"], b["y"], c["z"], c, anyA["z"], anyB["c"]);
console.log((a as unknown) === c, (b as unknown) === c, anyA === anyC);
// The widest first.
const direct: A = { s: "s" };
const wide: C = direct;
const middle: B = direct;
middle["m"] = 1; wide["w"] = ["w"]; direct["d"] = "d";
console.log(JSON.stringify(direct), JSON.stringify(middle), JSON.stringify(wide));
export {};
