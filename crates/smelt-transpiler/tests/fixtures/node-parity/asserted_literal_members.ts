interface Inner { a: number; b: number }
interface Item { id: number; label: string }
interface Late { name: string; tags: string[]; count: number; on: boolean; inner: Inner; items: Item[]; run: () => string }
interface Tagged { name: string; tags: string[] }
function show(label: string, f: () => unknown): void {
  try { console.log(label, f()); } catch (e) { console.log(label, (e as Error).name, (e as Error).message); }
}
function make(): Late { return { name: "p" } as Late; }
function nested(): Late { return { name: "n", tags: ["t"], count: 1, on: true, inner: { a: 1 }, items: [{ id: 1 }], run: () => "r" } as Late; }
function tagged(value: Tagged): string { return `${value.name}/${value.tags === undefined}/${Object.keys(value).join()}`; }
show("length", () => make().tags.length);
show("push", () => { make().tags.push("a"); return "done"; });
show("deep", () => make().inner.a);
show("call", () => make().run());
show("item", () => make().items[0]);
show("sum", () => make().count + 1);
show("concat", () => "v" + make().count);
show("template", () => `${make().tags}|${make().on}`);
show("not", () => !make().on);
show("if", () => (make().on ? "yes" : "no"));
show("compare", () => make().count > 0);
show("typeof", () => typeof make().tags + typeof make().run + typeof make().count);
show("nullish", () => make().tags ?? ["d"]);
show("chain", () => make().tags?.length);
show("in", () => "tags" in make());
show("entries", () => JSON.stringify(Object.entries(make())));
show("spread", () => JSON.stringify({ ...make(), extra: 1 }));
show("rest", () => { const { name, ...rest } = make(); return name + JSON.stringify(rest); });
show("destructure", () => { const { tags, count = 7 } = make(); return `${tags === undefined} ${count}`; });
show("nested json", () => JSON.stringify(nested()));
show("nested b", () => nested().inner.b === undefined);
show("nested label", () => nested().items[0].label === undefined);
show("nested call", () => nested().run());
show("nested sum", () => nested().count + 1);
show("nested map", () => nested().items.map((item) => item.label).join("-"));
show("pass", () => tagged(make()));
show("pass whole", () => tagged({ name: "w", tags: [] }));
show("write", () => { const late = make(); late.tags = ["x"]; late.tags.push("y"); return JSON.stringify(late); });
show("write keys", () => { const late = make(); late.count = 3; late.count += 1; return Object.keys(late).join() + late.count; });
show("list", () => [make(), nested()].map((late) => late.count === undefined).join());
show("log", () => make());
function local(): Late { const late = { name: "p" } as Late; return late; }
show("local", () => local().name + Object.keys(local()).join() + JSON.stringify(local()));
show("local tags", () => local().tags === undefined);
show("local length", () => local().tags.length);
