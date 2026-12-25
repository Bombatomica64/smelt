// An enum bound to a constant, and read by number and by name.
export {};
enum Colour {
  Red,
  Green = 5,
  Blue,
}
enum Name {
  A = "a",
  B = "b",
}
const pick = Colour;
console.log(pick.Green, pick.Blue, pick[5]);
const n = Name;
console.log(n.B, Object.keys(n).length);
function f(): number {
  const local = Colour;
  return local.Red + local.Blue;
}
console.log(f());
