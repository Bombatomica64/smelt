// `forEach` of an untyped value: a Map, a Set, an array or a method of its own.
{
  const w: any = new Map([["bad", "text"]]);
  w.forEach((v: any, k: any) => console.log(k, v));
  const m = new Map<string, number>([["a", 1]]);
  const am: any = m;
  am.forEach((v: any, k: any, q: any) => console.log(k, v, q === am));
  const s: any = new Set([3]);
  s.forEach((v: any, k: any) => console.log(v, k));
}

{
  class Bus {
    xs = [1, 2];
    forEach(f: (x: number, tag: string) => void): void {
      for (const x of this.xs) f(x, "t" + x);
    }
  }
  const b: any = new Bus();
  b.forEach((x: any, t: any) => console.log(x, t));
  const a: any = [5, 6];
  a.forEach((x: any, i: number, all: any) => console.log(x, i, all === a));
  a.forEach((x: number) => {
    console.log(x + 1);
  });
  let sum = 0;
  a.forEach((x: number) => {
    sum += x;
  });
  console.log(sum);
  const show = (x: any): void => console.log("show", x);
  a.forEach(show);
  new Set([9]).forEach(show);
  const o: any = { forEach: (f: any) => f("own") };
  o.forEach((x: any) => console.log(x));
  try {
    a.forEach((x: number) => {
      if (x === 6) throw new Error("six");
      console.log("ok", x);
    });
  } catch (e) {
    console.log((e as Error).message);
  }
  const n: any = { a: 1 };
  try {
    n.forEach((x: any) => x);
  } catch (e) {
    console.log((e as Error).message);
  }
  console.log(a.forEach((x: any) => x));
  const f = (xs: any): number => {
    let c = 0;
    xs.forEach((x: any) => {
      c += x.k;
    });
    return c;
  };
  console.log(f([{ k: 1 }, { k: 2 }]));
}
