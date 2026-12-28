function f(a: string) { return a + "!"; }
let count = 0;
const o = {
  get m() { count += 1; console.log("get m"); return f; },
  get deep() { console.log("get deep"); return { name: "d", hello(this: any, x: string) { return this.name + x; } }; },
};
function who(this: any) { return typeof this; }
console.log(o.m.bind(null)("bc"), who.call("s"));
const a: any = o;
console.log(a.deep.hello("1"), a["deep"].hello("2"), a.m.call(null, "3"), a.m.apply(null, ["4"]), a.m.bind(null, "5")(), count);
console.log(o.deep.hello("6"));
const mk = () => { console.log("mk"); return { f }; };
console.log((mk() as any).f.bind(null)("z"));
export {};
