// A narrow record in a wide slot is the same object, and so is each name it had.
const own: Record<string, string> = { a: "1" };
const other = own;
const wide: Record<string, string | string[]> = own;
wide["b"] = "2";
console.log(JSON.stringify(own), JSON.stringify(other), JSON.stringify(wide), (wide as unknown) === own);
own["c"] = "3";
other["d"] = "4";
delete own["a"];
console.log(JSON.stringify(wide), Object.keys(wide));
wide["e"] = ["5"];
console.log(Object.keys(own), "e" in own, JSON.stringify(wide));
try {
  console.log(own["e"]!.toUpperCase());
} catch (error) {
  console.log("refused", error instanceof TypeError);
}
delete wide["e"];
console.log(JSON.stringify(own), own);
const fill = (into: Record<string, string | string[]>, key: string): void => {
  into[key] = key;
};
fill(own, "f");
fill(other, "g");
console.log(JSON.stringify(own), Object.values(own).join(), Object.entries(own).length);
class Holder {
  parts: Record<string, string>;
  constructor(parts: Record<string, string>) { this.parts = parts; }
  widen(): Record<string, string | number> { return this.parts; }
}
const holder = new Holder(own);
holder.widen()["h"] = "8";
console.log(JSON.stringify(holder), JSON.stringify(own), JSON.stringify(wide));
const maybe: Record<string, string | undefined> = { x: "1" };
const sure = maybe as Record<string, string>;
sure["y"] = "2";
maybe["z"] = undefined;
console.log(JSON.stringify(maybe), "z" in sure, Object.keys(sure));
const literal: Record<string, string | string[]> = { p: "q" };
literal["r"] = ["s"];
console.log(JSON.stringify(literal));
const wider: Record<string, string | string[] | number> = wide;
wider["n"] = 1;
console.log(JSON.stringify(wider), JSON.stringify(wide), Object.keys(own).length);
