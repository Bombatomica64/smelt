// A regex keeps its state and its identity through erased values.
type Many = string | Map<string, number> | RegExp;
function pick(value: any): Many { return value; }
console.log(typeof pick(JSON.parse('"a"')));
const kept: Many[] = [/ab/g, new Map([["k", 1]])];
for (const one of kept) console.log(one instanceof RegExp);
const r = /a/g;
const same = pick(r);
console.log(same instanceof RegExp, same === r);
const m = pick(new Map([["k", 1]]));
console.log(m instanceof Map && m.get("k"));
const u: any = r;
r.exec("aaa");
console.log(u.lastIndex, r.lastIndex);
u.lastIndex = 2;
console.log(r.lastIndex, u.test("aaa"), r.lastIndex, u.lastIndex);
const back: RegExp = u;
back.lastIndex = 1;
console.log(back === r, r.lastIndex, u.lastIndex, JSON.stringify(u), Object.keys(u).length);
console.log("aaa".replace(back, "b"), u.lastIndex);
const bag: Record<string, unknown> = { r };
(bag.r as RegExp).lastIndex = 2;
console.log(r.lastIndex);
function f(x: string | RegExp): boolean { return x instanceof RegExp; }
console.log(f(/a/), f("a"));
