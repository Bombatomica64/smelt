export {};
class S { static #v = 1; static get v(): number { return this.#v; } static set v(x: number) { if (x < 0) throw new Error("neg"); this.#v = x; } static get only(): number { return 7; } static set sink(x: number) { S.#v += x; } static plain = 3; static make(): string { return "made"; } }
class Sub extends S { static own = 1; }
const cls: any = S;
console.log(cls.v, cls.only, cls.sink, cls.plain, cls.make(), Object.keys(cls).join());
cls.v = 5; cls.sink = 2; console.log(S.v, cls.v, Object.keys(cls).join());
try { cls.v = -1; console.log("not reached"); } catch (e) { console.log((e as Error).message, S.v); }
try { cls.only = 1; console.log("not reached"); } catch (e) { console.log(e instanceof TypeError, cls.only); }
const key: string = "v"; cls[key] = 8; console.log(cls[key], S.v, "v" in cls);
const sub: any = Sub; console.log(sub.only, sub.own, sub.plain);
class T { static get bad(): number { throw new Error("bad get"); } }
const t: any = T;
try { console.log(t.bad); } catch (e) { console.log((e as Error).message); }
try { Object.assign(cls, { v: -2 }); } catch (e) { console.log((e as Error).message, S.v); }
