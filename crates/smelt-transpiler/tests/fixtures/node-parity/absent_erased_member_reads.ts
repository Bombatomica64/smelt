// A plain read off an absent erased value throws; an optional one ends the chain.
function report(label: string, run: () => unknown): void {
  try { console.log(label, "value", String(run())); }
  catch (error) { console.log(label, (error as Error).name, (error as Error).message); }
}
type Loose = { inner?: any; list?: any[] };
function typed(o: Loose | undefined): void {
  report("t inner", () => o?.inner);
  report("t inner.x", () => o?.inner.x);
  report("t inner?.x", () => o?.inner?.x);
  report("t list0", () => o?.list?.[0]);
  report("t list0.x", () => o?.list?.[0].x);
  report("t list0?.x", () => o?.list?.[0]?.x);
}
const key: string = "k"; const at: number = 0; const dyn: any = "dyn";
for (const v of [undefined, null, 3, true, "txt", { a: { b: 1 } }, [7]] as any[]) {
  report("name", () => v.name);
  report("length", () => v.length);
  report("size", () => v.size);
  report("index", () => v[key]);
  report("number", () => v[at]);
  report("dynamic", () => v[dyn]);
  report("nested", () => v.a.b);
  report("call", () => typeof v.call);
  report("abort", () => v.abort);
  report("typeof", () => typeof v.zip);
  report("?.name", () => v?.name);
  report("?.length", () => v?.length);
  report("?.[key]", () => v?.[key]);
  report("?.[at]", () => v?.[at]);
  report("?.[dyn]", () => v?.[dyn]);
  report("?.a.b", () => v?.a.b);
  report("?.a?.b", () => v?.a?.b);
  report("?.missing?.x", () => v?.missing?.x);
  report("?.missing.x", () => v?.missing.x);
  report("?.call", () => typeof v?.call);
  report("?.valueOf", () => typeof v?.valueOf);
  report("?.abort", () => v?.abort);
  report("?.run?.()", () => v?.run?.());
  report("?.constructor", () => typeof v?.constructor === "undefined");
  report("&&", () => v && v.name);
  report("??", () => (v ?? { name: "d" }).name);
  report("guard", () => (typeof v === "object" && v !== null && "a" in v ? v.a.b : "no"));
}
typed(undefined); typed({}); typed({ inner: 1, list: [] }); typed({ inner: { x: 2 }, list: [{ x: 3 }] });
