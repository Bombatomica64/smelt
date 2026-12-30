// A part of a record that something wrote through `any` is read where the program
// reads it: a part moved out of the record, or looked at in place, does not pass
// over a value kept beside its field.
type In = { word: string; list: string[] };
type Rec = { name: string; tags: string[]; inner: In };
class Point {
  label: string;
  inner: In;
  constructor(label: string, inner: In) {
    this.label = label;
    this.inner = inner;
  }
}
const make = (n: string): Rec => ({ name: n, tags: [n, n], inner: { word: `${n}w`, list: [n] } });
function put(target: any, key: string, value: any): void {
  target[key] = value;
}
function attempt(label: string, run: () => string): void {
  try {
    console.log(label, run());
  } catch (error) {
    console.log(label, error instanceof TypeError ? error.message : "?");
  }
}
const size = (text: string): number => text.length;
const both = (inner: In): string => inner.word + inner.list.join("+");
function parts(record: Rec): [string, string[]] {
  return [record.name, record.tags];
}

attempt("last read", () => {
  const record = make("a");
  put(record, "name", "typed");
  const { name, tags, inner } = record;
  return name + tags.length + both(inner);
});
attempt("last read of a number", () => {
  const record = make("b");
  put(record, "name", 5);
  const name = record.name;
  return `${name}`;
});
attempt("looked at a number", () => {
  const record = make("c");
  put(record, "name", 5);
  return `${size(record.name)}`;
});
attempt("length of a number", () => {
  const record = make("d");
  put(record, "tags", 7);
  return `${record.tags.length}`;
});
attempt("inner part", () => {
  const record = make("e");
  put(record.inner, "word", 8);
  const inner = record.inner;
  return both(inner);
});
attempt("each part", () => {
  const all = [make("f"), make("g")];
  put(all[1], "name", false);
  const out: string[] = [];
  for (const { name, tags } of all) out.push(name.toUpperCase() + tags.length);
  return out.join();
});
attempt("returned parts", () => {
  const record = make("h");
  put(record, "tags", "none");
  const [name, tags] = parts(record);
  return name + tags.join("-");
});
attempt("instance", () => {
  const point = new Point("p", { word: "w", list: ["k"] });
  put(point, "label", 3);
  const label = point.label;
  return label.trim();
});
attempt("order", () => {
  const record = make("i");
  const name = record.name;
  put(record, "name", 1);
  console.log("written");
  return `${name.length} ${typeof record.name}`;
});
