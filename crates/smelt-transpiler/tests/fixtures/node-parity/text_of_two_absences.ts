// The text of a value that may be null and may be left out: each absence has its
// own word, and a value has the text it has alone.
class Named {
  name: string;
  constructor(name: string) { this.name = name; }
  toString(): string { return `<${this.name}>`; }
}
class Plain { n = 1; }
interface Row {
  text?: string | null;
  count?: number | null;
  flag?: boolean | null;
  big?: bigint | null;
  list?: number[] | null;
  record?: { k: string } | null;
  named?: Named | null;
  plain?: Plain | null;
  either?: string | number | null;
}
function show(r: Row): string {
  return [
    `${r.text}`, `${r.count}`, `${r.flag}`, `${r.big}`, `${r.list}`,
    `${r.record}`, `${r.named}`, `${r.plain}`, `${r.either}`,
  ].join(" ");
}
console.log(show({}));
console.log(show({
  text: null, count: null, flag: null, big: null, list: null,
  record: null, named: null, plain: null, either: null,
}));
console.log(show({
  text: "é😀", count: -0, flag: false, big: 12n, list: [1, 2],
  record: { k: "v" }, named: new Named("a"), plain: new Plain(), either: 1e21,
}));
const rows: Row[] = [{ text: "a" }, { text: null }, {}, { text: "" }];
console.log(rows.map((r) => `${r.text}`).join());
console.log(rows.map((r) => String(r.text)).join(), "+" + rows[0].text + rows[1].text + rows[2].text);
function same<T>(value: T): T { return value; }
console.log(same(rows).length);
