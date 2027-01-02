// Headers, search parameters and forms of type `any`, walked as Node walks them.
function each(x?: any): void {
  x.forEach((value: any, key: any, all: any) => {
    console.log(key, value, all === x);
  });
}
each(new Map([["a", 1]]));
each(new Set(["s"]));
each([5]);
each({ forEach: (f: (x: number, y: number, z: unknown) => void) => f(7, 8, null) });
const form: any = new FormData();
form.append("n", "1");
each(form);
const headers: any = new Headers({ b: "2", a: "1" });
each(headers);
const query: any = new URLSearchParams("x=1&y=2&x=3");
each(query);
query.forEach((value: any, key: any) => {
  console.log("live", key, value);
  if (key === "x") query.delete("y");
});
// What is added, replaced or deleted on the way is seen by the walk.
for (const [name, value] of headers) {
  console.log("live", name, value);
  if (name === "a") headers.append("c", "3");
  if (name === "b") headers.set("c", "4");
  if (name === "c") headers.delete("c");
}
form.append("f", new File(["abc"], "f.txt"));
for (const [name, value] of form) {
  console.log("live", name, typeof value === "string" ? value : value.name);
  if (name === "n") form.append("m", "2");
  if (name === "m") form.delete("m");
}
form.delete("f");
form.set("b", new Blob(["x"]), "named.txt");
form.append("c", new Blob(["xy"]), undefined);
console.log(form.get("b").name, form.get("c").name, form.get("c").size);
form.delete("b");
form.delete("c");
try {
  query.forEach(5);
} catch (error) {
  console.log(error instanceof TypeError);
}
for (const [name, value] of headers.entries()) console.log(name, value);
for (const [name, value] of headers) console.log(name, value);
console.log([...form], [...query.keys()], Array.from(headers.values()));
console.log(typeof headers.entries, typeof headers.forEach, query.entries().next().value);

function show(init: any): void {
  console.log([...new Headers(init)].map(([name, value]) => `${name}=${value}`).join("&"));
}
show({ a: "1", B: "2" });
show([["x", "1"], ["x", "2"]]);
show(headers);
show(undefined);
show({ n: 5 });

// A list of promises of type `any`.
const later = (n: number) => new Promise<number>((done) => setTimeout(() => done(n), 1));
const list: any = [1, later(2), "x"];
console.log(JSON.stringify(await Promise.all(list)), await Promise.race(list));
const settled: any = await Promise.allSettled([later(1), Promise.reject(new Error("no"))] as any);
console.log(settled.map((one: any) => one.status).join());
try {
  await Promise.all([later(1), Promise.reject(new Error("bad"))] as any);
} catch (error) {
  console.log((error as Error).message);
}
