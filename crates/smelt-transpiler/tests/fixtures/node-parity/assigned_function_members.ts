export {};
type Fn = (value: any) => any;
interface Kit extends Fn { one(x: number): number; three: number }
const src: any = { one: (x: number) => x + 1, three: 3 };
const kit: Kit = ((value: any) => value) as Kit;
const back = Object.assign(kit, src);
console.log(typeof kit.one, kit.three, Object.keys(kit).join(), kit("v"), kit.one(4), back === kit);
(kit.one as any).mark = "m"; console.log((kit.one as any).mark, (src.one as any).mark);
const f: Kit = ((x: number) => x) as any; Object.assign(f, { three: 1 }, { extra: 2 }); console.log(f.three, (f as any).extra, f(7), Object.keys(f).join());
function plain(): number { return 1; }
Object.assign(plain, { label: "p" }); console.log((plain as any).label, plain());
function held(g: any): any { Object.assign(g, { n: 5 }); return g.n; }
const h = () => 2; console.log(held(h), (h as any).n, h());
