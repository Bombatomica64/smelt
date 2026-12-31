// A generic object seen at a wider type argument, and written there. No `any`.
class Holder<V> {
  value: V;
  constructor(value: V) {
    this.value = value;
  }
  set(value: V): void {
    this.value = value;
  }
  fill(value: V): Holder<V> {
    [1].forEach(() => {
      this.value = value;
    });
    return this;
  }
  get(): V {
    return this.value;
  }
}
class Count extends Holder<number> {}
class Shelf<V> {
  spare?: V;
  items: V[] = [];
}
class Outer<V> {
  inner: Holder<V>;
  constructor(inner: Holder<V>) {
    this.inner = inner;
  }
  put(value: V): void {
    this.inner.value = value;
  }
}
function show(name: string, text: string): void {
  console.log(name, text);
}

const direct = new Holder<number>(1);
const directWide: Holder<unknown> = direct;
directWide.value = "free";
show("direct", `${directWide.value} ${direct.value} ${JSON.stringify(direct)} ${typeof direct.value}`);
direct.value = 2;
show("again", `${directWide.value} ${direct.value + 1}`);
directWide.value = 7;
show("back", `${direct.value + 1}`);

const union = new Holder<number>(1);
const unionWide: Holder<number | string> = union;
unionWide.value = "free";
show("union", `${unionWide.value} ${union.value} ${typeof union.value}`);
const unionWider: Holder<unknown> = unionWide;
unionWider.value = true;
show("chain", `${unionWider.value} ${unionWide.value} ${union.value}`);

const method = new Holder<number>(1);
const methodWide: Holder<unknown> = method;
methodWide.set("free");
show("method", `${methodWide.value} ${method.value} ${methodWide.get()}`);
methodWide.set(4);
show("method", `${methodWide.value} ${method.value + 1}`);
show("closure", `${methodWide.fill("full").value} ${method.value}`);

const count = new Count(1);
const countWide: Holder<unknown> = count;
countWide.value = "free";
show("subclass", `${count.value} ${JSON.stringify(count)}`);

const shelf = new Shelf<number>();
const shelfWide: Shelf<unknown> = shelf;
shelfWide.spare = "d";
show("optional", `${shelf.spare} ${JSON.stringify(shelf)}`);
shelfWide.spare = undefined;
show("optional", `${shelf.spare}`);
shelfWide.items = [1, 2];
shelf.items.push(3);
show("list", `${shelf.items.join()} ${JSON.stringify(shelfWide.items)}`);

const rows = new Holder<number[]>([1]);
const rowsWide: Holder<unknown> = rows;
rowsWide.value = "none";
show("whole list", `${rows.value} ${JSON.stringify(rows)}`);

const inner = new Holder<number>(1);
const outer = new Outer<number>(inner);
const outerWide: Outer<unknown> = outer;
outerWide.inner.value = "deep";
show("held", `${inner.value} ${outer.inner.value}`);
outerWide.put("deeper");
show("held", `${inner.value} ${outer.inner.value}`);

const held: Holder<unknown>[] = [new Holder<number>(1), new Holder<string>("a")];
for (const one of held) one.value = null;
show("listed", held.map((one) => String(one.value)).join());

const called = new Holder<number>(2);
const calledWide: Holder<unknown> = called;
const put = (value: unknown): void => calledWide.set(value);
put("closure");
show("called", String(called.value));

function store<T>(holder: Holder<T>, value: T): void {
  holder.value = value;
}
const run: (holder: Holder<unknown>, value: unknown) => void = store;
run(called, "function value");
show("called", String(called.value));

const maybe: Holder<unknown> | undefined = held.length > 0 ? called : undefined;
const optional: unknown = "optional";
maybe?.set(optional);
show("called", String(called.value));

class Slot<V> {
  private held: V;
  constructor(held: V) {
    this.held = held;
  }
  get current(): V {
    return this.held;
  }
  set current(value: V) {
    this.held = value;
  }
}
const slot = new Slot<number>(5);
const slotWide: Slot<unknown> = slot;
slotWide.current = "setter";
show("setter", `${slotWide.current} ${JSON.stringify(slot)}`);
