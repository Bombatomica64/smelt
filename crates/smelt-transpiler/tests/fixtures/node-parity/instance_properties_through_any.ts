// Reads, writes, enumerations and copies of a class instance through `any`.
class A { x = 1; y: string | undefined = undefined; z?: number; list: number[] = [1]; readonly k = "k"; constructor(public p: number) {} up(): void { this.x++; this.y = "y"; this.z = 3; this.list = [4, 5]; } }
const t = new A(9); const a: any = t;
console.log(JSON.stringify(a), Object.keys(a).join(), "z" in a, a.hasOwnProperty("up"));
a.up(); t.up();
console.log(JSON.stringify(a), Object.values(a).length, Object.entries(a).map((e: any) => e[0]).join(), "z" in a);
const copy = { ...a }; a.x = 50; console.log(copy.x, a.x, t.x);
Object.assign(a, { x: 60, extra: 1 }); console.log(t.x, a.extra, Object.keys(t).join(), JSON.stringify(t));
console.log(t); console.log(a);
delete a.extra; console.log("extra" in a, a);
for (const k in a) console.log(k, typeof a[k]);
a["x"] = 70; const key: string = "p"; a[key] = 8; console.log(t.x, t.p, a[key]);
a.list.push(6); console.log(t.list.join(), a.list === a.list, a.list.length); t.list.push(7); console.log(a.list.join());
const m = new Map<any, number>([[a, 1]]); console.log(m.get(t), a === (t as any));
a.up = () => { t.x = -1; }; a.up(); console.log(a.x, Object.keys(a).join());
