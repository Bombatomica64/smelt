// Functions a class instance holds, reached from the untyped side.
type Hook = (n: number) => number;
class Reg { cb: Hook = (n) => n; cbs: Hook[] = []; n = 0; by: Record<string, Hook> = {}; tag = "";
  set(k: number): void { this.cb = (n) => n * k; this.cbs = [(n) => n + k]; this.n = k; this.by = { z: (n) => n - k }; this.tag = "t" + k; }
  run(): number { return this.cb(2) + this.cbs[0]!(2); } }
const reg: any = new Reg(); console.log(reg.n, reg.cb(3), reg.cbs.length);
reg.set(10); console.log(reg.n, reg.tag, reg.cb(3), reg.cbs.length, reg.cbs[0](1), reg.by.z(1), reg.run());
reg.cb = (n: number) => n + 0.5; reg.cbs.push((n: number) => n); reg.n = 3; console.log(reg.run(), reg.cbs.length, reg.n);
class Reg2 { cbs: Hook[] = []; n = 0; set(k: number): void { this.cbs = [(n) => n + k]; this.n = k; } }
const typed2 = new Reg2(); const reg2: unknown = typed2; const v = reg2 as { n: number; cbs: Hook[] };
console.log(v.n); typed2.set(4); console.log(v.n, v.cbs.length); typed2.cbs.push((n) => n); console.log(v.cbs.length);
const all: any[] = [typed2]; typed2.set(8); console.log(all[0].n, all[0].cbs[0](1)); typed2.set(9); console.log(all[0].n, all[0].cbs[0](1));
class Reg3 { hooks: ((n: number) => number)[] = []; keep(bag: { hooks: ((n: number) => number)[] }) { this.hooks = bag.hooks; this.hooks.push((n) => n * 100); return this.hooks.length; } }
const reg3: any = new Reg3();
const list = [(n: number) => n + 1];
const bag = { hooks: list };
console.log(reg3.keep(bag), list.length, reg3.hooks[1](2));
class Reg4 { rows: number[] = []; n = 0; one: { a: number } = { a: 1 };
  keep(rows: number[]): number { this.rows = rows; this.rows.push(9); this.n = 5; this.one = { a: 7 }; return this.rows.length; }
}
const reg4: any = new Reg4(); console.log(reg4.rows.length); const rows: any = [1];
console.log(reg4.keep(rows), rows.length, reg4.rows[1], reg4.n, reg4.one.a);
