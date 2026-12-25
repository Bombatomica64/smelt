// When the promise of an async function seen at a wider result type settles.
{
  const f = async (): Promise<number> => 1;
  const g: () => Promise<number | string> = f;
  const h: () => Promise<unknown> = f;
  Promise.resolve()
    .then(() => console.log("t1"))
    .then(() => console.log("t2"))
    .then(() => console.log("t3"))
    .then(() => console.log("t4"));
  g().then((v) => console.log("g", v));
  h().then((v) => console.log("h", v));
}

{
  const f = async (x: number): Promise<number> => x + 1;
  const a: any = f;
  const back: (x: number) => Promise<number> = a;
  const wide: (x: number) => Promise<any> = f;
  const tick = (n: number): void => {
    let i = 0;
    const go = (): void => {
      if (i++ < n) {
        console.log("t", i);
        Promise.resolve().then(go);
      }
    };
    Promise.resolve().then(go);
  };
  tick(6);
  back(1).then((v) => console.log("back", v));
  wide(2).then((v) => console.log("wide", v));
  a(3).then((v: number) => console.log("any", v));
  f(4).then((v) => console.log("f", v));
  class R {
    async go(): Promise<number> {
      return 9;
    }
  }
  const r: any = new R();
  r.go().then((v: number) => console.log("r", v));
  const o: { go(): Promise<number | null> } = new R();
  o.go().then((v) => console.log("o", v));
  const t = async (): Promise<number> => {
    throw new Error("t");
  };
  const tt: () => Promise<number | string> = t;
  tt().catch((e) => console.log("caught", (e as Error).message));
}
