export {};
const proto = { set s(v: number) { console.log("proto set", v); (this as any)._s = v; }, get s(): number { return (this as any)._s; }, get only(): number { return 1; } };
const o: any = Object.create(proto);
o.s = 3;
console.log(o.s, Object.keys(o).join());
try { o.only = 2; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
class S { static #v = 1; static get v(): number { return this.#v; } static set v(x: number) { if (x < 0) throw new Error("neg"); this.#v = x; } }
const cls: any = S;
try { cls.v = 5; console.log(S.v); cls.v = -1; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
try { S.v = -1; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
class T { set only(v: number) { throw new Error("set only " + v); } get g(): number { throw new Error("get g"); } }
const t = new T(); const u: any = t;
try { t.only = 1; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
try { u.only = 2; console.log("not reached"); } catch (e) { console.log((e as Error).message); }
console.log(u.only);
const bad: Record<string, number> = { get g(): number { throw new Error("bad g"); } };
try { console.log(bad.g); } catch (e) { console.log((e as Error).message); }
const k: string = "g";
try { console.log(bad[k]); } catch (e) { console.log((e as Error).message); }
try { Object.assign(u, { only: 3 }); } catch (e) { console.log((e as Error).message); }
try { const copy: any = { ...bad }; console.log(copy); } catch (e) { console.log((e as Error).message); }
