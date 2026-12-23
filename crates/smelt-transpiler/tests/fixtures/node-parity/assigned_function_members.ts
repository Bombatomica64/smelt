export {};
type Fn = (value: any) => any;
const src: any = { one: (x: number) => x + 1, three: 3 };
const kit: Fn = (value: any) => value;
Object.assign(kit, src);
const seen = kit as any;
console.log(typeof seen.one, seen.three, Object.keys(kit).join(), kit("v"), seen.one(4));
seen.one.mark = "m";
console.log(seen.one.mark, src.one.mark);
Object.assign(kit, src, { extra: 2 });
console.log(seen.extra, Object.keys(kit).join());
function plain(): number { return 1; }
Object.assign(plain, { label: "p" });
console.log((plain as any).label, plain());
function held(g: any): any { Object.assign(g, { n: 5 }); return g.n; }
const h = () => 2;
console.log(held(h), (h as any).n, h());
