// A property of a generic class that no class extends, written through `any`.
class Holder<V> {
  value: V;
  label: string;
  note?: string;
  constructor(value: V, label: string) {
    this.value = value;
    this.label = label;
  }
  size(): number {
    return this.label.length;
  }
  shown(): string {
    return `${this.label}/${this.value}`;
  }
}
class Pair<A, B> {
  first: A;
  second: B;
  items: A[] = [];
  constructor(first: A, second: B) {
    this.first = first;
    this.second = second;
  }
}
function put(target: any, key: string, value: any): void {
  target[key] = value;
}
function label<T>(holder: Holder<T>): string {
  return `${holder.label}`;
}

const narrow: Holder<number> = new Holder<number>(1, "one");
put(narrow, "label", 5);
console.log(`${narrow.label}`, JSON.stringify(narrow), narrow.shown(), label(narrow));
narrow.label = "again";
console.log(narrow.label.length, narrow.size(), JSON.stringify(narrow));
put(narrow, "value", "text");
console.log(`${narrow.value}`, typeof narrow.value, JSON.stringify(narrow), narrow.shown());
narrow.value = 8;
console.log(narrow.value + 1, JSON.stringify(narrow));
put(narrow, "note", 6);
console.log(`${narrow.note}`, "note" in narrow, JSON.stringify(narrow));
delete narrow.note;
console.log(narrow.note, "note" in narrow, JSON.stringify(narrow));

// Held at other type arguments, it is the same object.
const wides: Holder<unknown>[] = [narrow, new Holder<string>("t", "two")];
const wide = wides[0];
put(wide, "label", true);
console.log(`${wide.label}`, `${narrow.label}`, label(wide), wide.shown(), `${wides[1].label}`);
wide.label = "wide";
console.log(narrow.label.length, wide.label === narrow.label, JSON.stringify(narrow));
wide.value = "free";
console.log(`${wide.value}`, `${narrow.value}`, JSON.stringify(narrow));

const pair = new Pair<string, number[]>("a", [1]);
put(pair, "second", "none");
put(pair, "items", 3);
console.log(`${pair.second}`, `${pair.items}`, JSON.stringify(pair));
pair.second = [2, 3];
pair.items = ["b"];
console.log(pair.second.length, pair.items.concat(["c"]).join(), JSON.stringify(pair));

// What a parameter's type does not hold is kept as it is, an object too.
put(narrow, "value", { deep: 1 });
console.log(JSON.stringify(narrow), typeof narrow.value);
narrow.value = 3;
console.log(narrow.value + 1, JSON.stringify(narrow));
class Token {
  kind: string[] | "*" = "*";
}
const token = new Token();
put(token, "kind", 5);
console.log(`${token.kind}`, JSON.stringify(token));
token.kind = ["a"];
console.log(JSON.stringify(token));

// A view of a view reads what the object keeps.
function through<T>(holder: Holder<T>): Holder<unknown> {
  return holder;
}
const outer = through<unknown>(wide);
put(outer, "value", "kept");
console.log(`${outer.value}`, `${wide.value}`, `${narrow.value}`);
outer.value = 6;
console.log(narrow.value * 2, `${wide.value}`, JSON.stringify(outer));
