// `==` over a union with a `symbol` arm: a symbol equals itself alone, and
// nothing converts it. The other arms keep their own rules.
type Key = string | number | symbol;

const mark = Symbol("a");
const other = Symbol("a");
const keys: Key[] = ["1", 1, mark, "Symbol(a)"];
const flags: (boolean | symbol)[] = [true, mark];

function compare(): void {
  for (const key of keys) {
    console.log(key == "1", key == 1, key == mark, key == other, key != "Symbol(a)");
  }
  for (const key of keys) {
    console.log(key === "1", key === 1, key === mark, key !== other);
  }
  for (const flag of flags) {
    console.log(keys.map((key) => key == flag).join(" "));
  }
}
compare();
const table: Record<string, Key> = { name: "jay", age: 7, tag: mark };
console.log(table["name"] == "jay", table["age"] == "7", table["tag"] == "Symbol(a)");
