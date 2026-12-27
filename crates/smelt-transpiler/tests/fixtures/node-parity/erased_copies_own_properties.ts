// A spread, a rest or `Object.assign` of an untyped value copies its own properties, not its class.
{
  class Base {
    a = 1;
    get g(): number {
      return 5;
    }
    base(): string {
      return "b";
    }
  }
  class K extends Base {
    b = 2;
    own = (): string => "own";
    toJSON(): string {
      return "json";
    }
    static s = 3;
  }
  const x: any = new K();
  const c: any = { ...x };
  console.log(Object.keys(c).join(), typeof c.toJSON, typeof c.base, typeof c.own, c.g, c instanceof K);
  console.log(JSON.stringify(c), c === x, c.constructor === Object);
  const { a, ...rest } = x;
  console.log(a, Object.keys(rest).join(), typeof rest.toJSON, rest instanceof K, JSON.stringify(rest));
  const d: any = Object.assign({}, x);
  console.log(typeof d.toJSON, d instanceof K, JSON.stringify(d), d.own());
  const w: any = { z: 1, ...x, y: 2 };
  console.log(JSON.stringify(w), typeof w.base, "base" in w);
  const fn = (o: any): any => ({ ...o });
  console.log(typeof fn(x).toJSON, typeof fn(new Base()).base);
  const p = Object.create({ inh: 1 });
  p.o = 2;
  const pc: any = { ...p };
  console.log(pc.inh, pc.o, "inh" in pc);
  c.b = 9;
  console.log(x.b);
  const k = Symbol("k");
  const sy: any = { [k]: 1, z: 2 };
  const sc: any = { ...sy };
  console.log(sc[k], sc.z);
  const it: any = {
    *[Symbol.iterator]() {
      yield 7;
    },
  };
  const ic: any = { ...it };
  console.log([...ic].join());
}

{
  const m: any = new Map([["a", 1]]);
  const mc: any = { ...m };
  console.log(Object.keys(mc).length, mc instanceof Map, typeof mc.get);
  const s: any = new Set([1]);
  console.log(JSON.stringify({ ...s }));
  const dt: any = new Date(0);
  const dc: any = { ...dt };
  console.log(JSON.stringify(dc), typeof dc.getTime, dc instanceof Date);
  const er: any = new Error("boom");
  const ec: any = { ...er };
  console.log(JSON.stringify(ec), ec.message, ec instanceof Error);
  const re: any = /x/g;
  const rc: any = { ...re };
  console.log(JSON.stringify(rc), rc.source);
  const ar: any = [1, 2];
  const ac: any = { ...ar };
  console.log(JSON.stringify(ac), ac.length);
  const st: any = "ab";
  console.log(JSON.stringify({ ...st }));
  const f: any = Object.assign(() => 1, { p: 2 });
  const fc: any = { ...f };
  console.log(JSON.stringify(fc), typeof fc);
  class S {
    static q = 1;
    static m(): number {
      return 2;
    }
  }
  const sv: any = S;
  const vc: any = { ...sv };
  console.log(JSON.stringify(vc), typeof vc.m, vc.name);
  const nul: any = null;
  console.log(JSON.stringify({ ...nul }));
}
