// The same through names of any and unknown.
type Texts = Record<string, string>;
type Lists = Record<string, string[]>;
const seen: any[] = [];
const make = (): Texts | Lists => {
  const results: Texts | Lists = {};
  seen.push(results);
  return results;
};
const lists = make() as Lists;
lists["late"] = ["x"];
console.log(JSON.stringify(seen[0]), seen[0].late.length, seen[0] === lists, "late" in seen[0]);
seen[0].more = ["y"];
seen[0].late.push("z");
console.log(JSON.stringify(lists), lists["more"]!.length);
delete seen[0].late;
console.log(JSON.stringify(lists), Object.keys(lists), { ...lists }, { ...seen[0] });
console.log(lists, seen[0]);
const own: Texts = { a: "1" };
const erased: any = own;
const wide: Record<string, string | string[]> = own;
wide["b"] = ["2"];
erased.c = "3";
erased.d = ["4"];
console.log(JSON.stringify(erased), JSON.stringify(wide), Object.keys(own), erased === wide);
const late: unknown = wide;
(late as Record<string, unknown>)["e"] = "5";
console.log(JSON.stringify(own["e"]), JSON.stringify(late), wide["e"]);
const back = erased as Lists;
back["f"] = ["6"];
console.log(JSON.stringify(wide["f"]), JSON.stringify(erased.f));
const copy = structuredClone(lists);
copy["more"]!.push("copy");
console.log(JSON.stringify(copy), JSON.stringify(lists));

const outer = ((many: boolean): string | Texts | string[] | Lists => {
  const results: Texts | Lists = {};
  seen.push(results);
  if (many) {
    (results as Lists)["k"] = ["v"];
  }
  return results;
}) as (many: boolean) => string[] | Lists;
for (const many of [false, true]) {
  const answer = outer(many) as Lists;
  answer["late"] = ["x"];
  console.log(JSON.stringify(answer), JSON.stringify(seen[seen.length - 1]));
}
