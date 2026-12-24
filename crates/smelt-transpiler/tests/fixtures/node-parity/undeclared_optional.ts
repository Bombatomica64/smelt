// An object handed to a type with an optional property it does not declare is
// the same object: `===`, writes both ways, and whatever it already holds there.
interface Named { name: string }
interface Labeled { name: string; size?: number }
interface Tagged { name: string; size?: string }
interface Titled { name: string; size?: number; title?: string }

// Plain slots, arms of a union, parts of a container.
const named: Named = { name: "a" };
const labeled: Labeled = named;
labeled.name = "b";
console.log(named === labeled, named.name, labeled.size);
named.name = "c";
console.log(labeled.name);

function pick(flag: boolean, own: Named): Labeled | string { return flag ? own : "none"; }
const arm = pick(true, named);
if (typeof arm !== "string") { arm.name = "d"; console.log(named.name, arm === named); }

const list: Named[] = [{ name: "x" }, { name: "y" }];
const seen: Labeled[] = list;
seen[0].name = "z";
console.log(list[0].name, seen[0] === list[0]);

// Every way to write the property.
const wrote: Named = { name: "w" };
const w: Labeled = wrote;
function setSize(target: Labeled, size: number): void { target.size = size; }
function grow<T extends Labeled>(target: T): void { target.size = (target.size ?? 0) + 1; }
setSize(w, 1);
console.log(w.size, JSON.stringify(wrote), Object.keys(wrote).join());
grow(w);
console.log(w.size, JSON.stringify(wrote));
delete w.size;
console.log(w.size, "size" in w, JSON.stringify(wrote));
w.size ??= 7;
w.size ??= 8;
console.log(w.size);
Object.assign(w, { size: 9 });
console.log(w.size, JSON.stringify(wrote));
const key: "size" = "size";
w[key] = 10;
console.log(w.size);
[1, 2].forEach((step) => { w.size = (w.size ?? 0) + step; });
console.log(w.size, JSON.stringify(wrote));
const erased: any = w;
erased.size = 20;
console.log(w.size, JSON.stringify(wrote));

// Absent, undefined and set, to everything that looks at the whole object.
function show(own: Named, view: Labeled): void {
  console.log("size" in view, "size" in own, Object.keys(own).join(), Object.keys(view).join());
  console.log(JSON.stringify(own), JSON.stringify(view), JSON.stringify({ ...own }), JSON.stringify({ ...view }));
  console.log(own, view);
}
const states: Named = { name: "s" };
const state: Labeled = states;
show(states, state);
state.size = undefined;
show(states, state);
state.size = 3;
show(states, state);

// What the object was built with is read back, whatever type it came through.
const full = { name: "f", size: 3 };
const through: Named = full;
const back: Labeled = through;
console.log(back.size, back === through);
back.size = 4;
console.log(full.size, JSON.stringify(through));
full.size = 5;
console.log(back.size);

class Sized { name = "k"; size = 6; }
const instance = new Sized();
const base: Named = instance;
const again: Labeled = base;
console.log(again.size);
again.size = 60;
console.log(instance.size);

const loose: any = { name: "l", size: 7 };
const fromAny: Named = loose;
const viewAny: Labeled = fromAny;
console.log(viewAny.size);
const parsed: Named = JSON.parse('{"name":"j","size":8}');
const viewParsed: Labeled = parsed;
console.log(viewParsed.size, JSON.stringify(parsed));
const added: Named = { name: "e" };
(added as any).size = 9;
const viewAdded: Labeled = added;
console.log(viewAdded.size);

// Two records deep, and two views of one object.
const deep: Titled = labeled;
deep.title = "t";
deep.size = 11;
console.log(labeled.size, JSON.stringify(named), named === (deep as Named));
const other: Tagged = { name: "o", size: "large" };
const plain: Named = other;
const viewed: Tagged = plain;
console.log(viewed.size, other === viewed);

// A generic slot, as a response's options are.
interface Options<S extends number = number> { headers?: string[]; status?: S; text?: string }
interface Request { headers?: string[]; method?: string }
class Context {
  sent: string[] = [];
  body(data: string, init?: Options): void {
    if (init) { this.sent.push(`${data} ${init.status ?? 200} ${init.text ?? "-"} ${(init.headers ?? []).join()}`); }
  }
}
const context = new Context();
const request: Request = { headers: ["a"], method: "GET" };
context.body("one", request as Options);
const withStatus = { headers: ["b"], status: 404, method: "POST" };
const asRequest: Request = withStatus;
context.body("two", asRequest);
console.log(context.sent.join(";"));
function report(init: Options): void { init.status = 500; init.headers?.push("late"); }
report(asRequest);
console.log(withStatus.status, withStatus.headers.join(), JSON.stringify(asRequest));
