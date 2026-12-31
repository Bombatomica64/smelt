// A method of a generic class, called at a wider type argument, that a subclass overrides.
class Holder<V> {
  value: V;
  constructor(value: V) {
    this.value = value;
  }
  set(value: V): string {
    this.value = value;
    return "plain";
  }
}
class Loud<V> extends Holder<V> {
  last: V;
  constructor(value: V) {
    super(value);
    this.last = value;
  }
  set(value: V): string {
    this.last = value;
    return `loud ${super.set(value)}`;
  }
}
class Louder<V> extends Loud<V> {
  all: string[] = [];
}
class Pair<K, V> extends Holder<V> {
  key: K;
  constructor(key: K, value: V) {
    super(value);
    this.key = key;
  }
}
function show(name: string, text: string): void {
  console.log(name, text);
}

const loud = new Loud<number>(1);
const wide: Holder<unknown> = loud;
show("overridden", wide.set("free"));
show("overridden", `${wide.value} ${loud.value} ${loud.last} ${JSON.stringify(loud)}`);
show("number", wide.set(4));
show("number", `${loud.value + 1} ${loud.last + 1}`);

const plain = new Holder<number>(1);
const plainWide: Holder<unknown> = plain;
show("own", `${plainWide.set("free")} ${plain.value}`);

const louder = new Louder<number>(1);
const union: Holder<number | string> = louder;
const wider: Holder<unknown> = union;
show("view of a view", wider.set(true));
show("view of a view", `${louder.value} ${louder.last} ${union.value} ${louder.all.length}`);
show("union", `${union.set("text")} ${louder.last} ${wider.value}`);

const pair = new Pair<string, number>("k", 1);
const pairWide: Holder<unknown> = pair;
show("inherited", `${pairWide.set("free")} ${pair.value} ${pair.key}`);
console.log(wide instanceof Loud, wider instanceof Louder, plainWide instanceof Loud);
