// Reading a part of an untyped value may run a getter, which writes the list that the
// name of the part is in.
const names = ["first", "second"];
const sneaky: any = {
  get first() {
    names[0] = "second";
    names.push("third");
    return names.length;
  },
  second: "plain",
};
function read(from: any, wanted: string[]): unknown[] {
  const out: unknown[] = [];
  for (let i = 0; i < 2; i++) {
    const name = wanted[i];
    if (name === "first") out.push(from[name], name);
    else out.push(from[name], name);
  }
  return out;
}
console.log(read(sneaky, names), names);
