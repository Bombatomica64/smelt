// An object literal with an untyped spread holds values of any type.
{
  const x: any = { s: "str", n: null, f: () => 1 };
  const a: any = { z: 1, ...x };
  console.log(a.s, a.z, a.n, typeof a.f, JSON.stringify(a));
  const b = { z: 1, ...x, y: 2 };
  console.log(b.s, b.y, JSON.stringify(b));
  const f = (o: any) => ({ k: "k", ...o });
  console.log(JSON.stringify(f({ n: 3 })));
}

{
  const base: any = { n: 1, s: "x", other: (a: number) => a * 2 };
  const merged = { ...base, call: (...params: unknown[]) => params[0] };
  console.log(merged.n, merged.s, merged.other(4), merged.call("first", 2), Object.keys(merged).join());
  const u: unknown = { n: 1 };
  const from = { ...(u as object), call: (x: number) => x + 1 };
  console.log(from.call(2), JSON.stringify(from));
  const late = { call: (x: number) => x + 1, ...base };
  console.log(late.call(5), late.s);
}
