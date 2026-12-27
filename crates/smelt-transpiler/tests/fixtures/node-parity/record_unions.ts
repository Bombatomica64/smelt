type Texts = Record<string, string>;
type Lists = Record<string, string[]>;
type Either = Texts | Lists;

const written = (many: boolean): Either => {
  const results: Either = {};
  if (many) {
    (results as Lists)["k"] = ["v"];
  } else {
    (results as Texts)["k"] = "v";
  }
  return results;
};
console.log("cast", JSON.stringify(written(true)), JSON.stringify(written(false)));

const kept: Either[] = [];
const make = (): Either => {
  const results: Either = {};
  kept.push(results);
  return results;
};
const lists = make() as Lists;
lists["late"] = ["x"];
lists["late"].push("y");
lists["7"] = [];
console.log("names", JSON.stringify(lists), JSON.stringify(kept[0]), kept[0] === lists);
console.log("asked", "late" in lists, "late" in kept[0]!, "none" in lists, lists["none"]);
console.log("keys", Object.keys(lists), Object.keys(kept[0]!), Object.values(lists).length, Object.entries(lists)[1]);
console.log(lists, kept[0]);
const copy: Lists = { ...lists, own: ["z"] };
copy["late"] = [];
console.log("spread", JSON.stringify(copy), JSON.stringify(lists), JSON.stringify({ ...kept[0] }));
delete lists["late"];
console.log("deleted", JSON.stringify(kept[0]), "late" in kept[0]!);
delete (kept[0] as Lists)["7"];
lists["b"] = ["1"];
lists["a"] = ["2"];
console.log("again", Object.keys(kept[0]!).join(), Object.keys(lists).join());
for (const key in lists) {
  console.log("in", key, lists[key]!.length);
}
(lists["new"] ??= []).push("n");
(lists["new"] ??= []).push("m");
console.log("filled", JSON.stringify(kept[0]));

const counts: Record<string, number> | Record<string, boolean> = {};
const numbers = counts as Record<string, number>;
for (const word of ["a", "b", "a"]) {
  numbers[word] = (numbers[word] ?? 0) + 1;
}
numbers["b"]! += 10;
numbers["a"]!++;
console.log("counted", JSON.stringify(counts), JSON.stringify(numbers));

const texts = written(false) as Lists;
try {
  console.log(texts["k"]!.push("no"));
} catch (error) {
  console.log("refused", error instanceof TypeError);
}
console.log("still", "k" in texts, Object.keys(texts));
texts["k"] = ["yes"];
console.log("replaced", texts["k"]!.length, JSON.stringify(texts));

const wide: Record<string, string | string[]>[] = [];
const outer = ((many: boolean): string | Texts | string[] | Lists => {
  const results: Either = {};
  wide.push(results as Record<string, string | string[]>);
  if (many) {
    (results as Lists)["k"] = ["v"];
  }
  return results;
}) as (many: boolean) => string[] | Lists;
for (const many of [false, true]) {
  const answer = outer(many) as Lists;
  answer["late"] = ["x"];
  console.log("among others", JSON.stringify(answer), JSON.stringify(wide[wide.length - 1]));
}
