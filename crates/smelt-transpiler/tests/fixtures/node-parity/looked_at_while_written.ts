// Code of the program runs while a value is looked at, and writes the place it
// was read from: a getter, a `toString`, a `valueOf`, a callback.
const show = (label: string, ...parts: unknown[]) => console.log(label, ...parts);

// An untyped variable that its own getter replaces.
let box: any = null;
const replace = () => {
  box = {
    get v() {
      box = { v: "second" };
      return "first";
    },
  };
};
replace();
show("getter", box.v, box.v);
replace();
show("optional getter", box?.v, box?.v);
replace();
show("computed getter", box["v"], box["v"]);

// A key whose text empties the list it is a key of.
let list: any = [10, 20, 30];
const key: any = {
  toString() {
    list.length = 1;
    list = [7, 8, 9];
    return "1";
  },
};
show("key", list[key], list);

// A field of a class instance, replaced by the conversion of its own value.
class Holder {
  held: any;
  items: number[] = [1, 2, 3];
  constructor() {
    this.held = {
      valueOf: () => {
        this.held = 5;
        return 40;
      },
      toString: () => {
        this.held = "after";
        return "before";
      },
    };
  }
  sum(): number {
    return Number(this.held) + 2;
  }
  text(): string {
    return `${this.held}/${this.held}`;
  }
  walk(): number[] {
    return this.items.map((item) => {
      this.items = [item];
      return item + this.items.length;
    });
  }
}
const holder = new Holder();
show("valueOf", holder.sum(), holder.held);
show("toString", new Holder().text());
show("walk", holder.walk(), holder.items);

// A dictionary entry that its own getter removes.
const entries: Record<string, any> = {};
entries.a = {
  get n() {
    delete entries.a;
    return 1;
  },
};
show("entry", entries.a.n, entries.a, Object.keys(entries));

// A list variable that the callback walking it replaces, and one it only reads.
let walked = [1, 2, 3];
show("replaced list", walked.map((x) => { walked = [x]; return x * 2; }), walked);
function read(xs: number[]): number[] {
  return xs.map((x, i, all) => x + all.length + xs.length);
}
show("read list", read([1, 2]));

// Both sides of a comparison read a variable that the other side's getter writes.
let left: any = null;
left = { get same() { left = { same: 2 }; return 1; } };
show("equal", left.same === left.same, left.same);
