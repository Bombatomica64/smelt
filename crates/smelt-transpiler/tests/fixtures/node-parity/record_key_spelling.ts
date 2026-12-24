type Value = number | string;

function reads(r: Record<string, number>): void {
  console.log(r.fooBar, r.Red, r.HTTPCode, r.snake_case, r.plain, r.missingKey);
  console.log(r["fooBar"], r["foo_bar"], r?.fooBar, r.fooBar ?? -1, r.missingKey ?? -1);
}

function unions(r: Record<string, Value>): string {
  const { fooBar, Red: red = "none", missingKey = "gone" } = r;
  return [fooBar, red, missingKey, r.fooBar === r["fooBar"]].join("|");
}

function writes(r: Record<string, number>): void {
  r.newKey = 1;
  r.newKey += 2;
  r.fooBar++;
  r.OtherKey ??= 9;
  r.OtherKey ??= 10;
  r.zeroKey ||= 4;
  r.absentKey &&= 5;
  const kept = (r.fooBar &&= r.fooBar + 6);
  console.log(kept, (r.lateKey ??= 7), "absentKey" in r);
  if (r.fooBar !== undefined) r.CopyOf = r.fooBar;
  delete r.Red;
  console.log(Object.keys(r).join(), Object.values(r).join(), "newKey" in r, "new_key" in r);
}

function both(r: Record<string, number>): number {
  return r.fooBar! * 10 + r.foo_bar!;
}

function declared(r: Record<"fooBar" | "BarBaz", number>): number {
  return r.fooBar * 2 + r.BarBaz;
}

function maybe(r?: Record<string, number>): number | undefined {
  return r?.fooBar;
}

function maybeAt(key: string, r?: Record<string, number>): number | undefined {
  return r?.[key];
}

function maybeList(r?: Record<string, string[]>): number {
  return r?.itemList?.length ?? -1;
}

function nested(r: Record<string, Record<string, number>>): string {
  return `${r.outerKey?.innerKey} ${r.outerKey?.InnerKey} ${r.OuterKey?.innerKey}`;
}

enum Colour { Red, Green = 5, DarkBlue }

function palette(): number {
  const colours = Colour;
  return colours.Red + colours.DarkBlue;
}

const pick = Colour;

reads({ fooBar: 1, Red: 2, HTTPCode: 3, snake_case: 4, plain: 5 });
console.log(unions({ fooBar: "a", Red: 0 }));
writes({ fooBar: 1, Red: 2 });
console.log(both({ fooBar: 1, foo_bar: 2 }));
console.log(declared({ fooBar: 1, BarBaz: 2 }));
console.log(maybe({ fooBar: 7 }), maybe(), maybe({ foo_bar: 7 }));
console.log(maybeAt("fooBar", { fooBar: 7 }), maybeAt("fooBar"), maybeAt("fooBar", {}));
console.log(maybeList({ itemList: ["a"] }), maybeList(), maybeList({}));
console.log(nested({ outerKey: { innerKey: 1, InnerKey: 2 } }));
console.log(palette(), pick.Green, pick.DarkBlue, pick[5]);
