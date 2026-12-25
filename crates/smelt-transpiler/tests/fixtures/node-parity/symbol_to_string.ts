// `toString` of a symbol is its text, as `String` answers.
const s = Symbol("s");
console.log(s.toString(), s.description);
function o(x = Symbol("d")) {
  return x.toString();
}
function p(x: symbol) {
  return x.toString();
}
function q(x: symbol) {
  return x.description;
}
console.log(o(), o(s), p(s), q(s), String(s), p(Symbol()));
export {};
