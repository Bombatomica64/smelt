// A value of an arm that the type says cannot exist arrives through a cast,
// `any` or `JSON.parse`. It stays whole, or the conversion throws a TypeError.
type State<T> = { matched: true; value: T } | { matched: false; value: undefined };
type Maybe<T> = { matched: true; value: T } | { matched: false; value?: undefined };
type Bare<T> = { k: "a"; v: T } | { k: "b" };
type Null<T> = { k: "a"; v: T } | { k: "b"; v: null };
function attempt(name: string, text: string, convert: () => unknown): void {
  let result = "";
  try {
    result = JSON.stringify(convert()) === text ? "whole" : "LOST";
  } catch (error) {
    result = error instanceof TypeError ? "whole" : "another error";
  }
  console.log(name, result);
}
const five = '{"matched":true,"value":5}';
const letter = '{"k":"a","v":5}';
const typed: State<number> = JSON.parse(five).value === 5 ? { matched: true, value: 5 } : { matched: false, value: undefined };
const erased: any = { matched: true, value: 5 };
const erasedLetter: any = { k: "a", v: 5 };
attempt("cast", five, () => {
  const s = typed as State<never>;
  return s;
});
attempt("any", five, () => {
  const s: State<never> = erased;
  return s;
});
attempt("any, optional", five, () => {
  const s: Maybe<never> = erased;
  return s;
});
attempt("any, no property", letter, () => {
  const s: Bare<never> = erasedLetter;
  return s;
});
attempt("any, null", letter, () => {
  const s: Null<never> = erasedLetter;
  return s;
});
attempt("parsed", five, () => {
  const s: State<never> = JSON.parse(five);
  return s;
});
attempt("parsed null", '{"matched":true,"value":null}', () => {
  const s: State<never> = JSON.parse('{"matched":true,"value":null}');
  return s;
});
attempt("parsed into null", '{"k":"b","v":5}', () => {
  const s: Null<never> = JSON.parse('{"k":"b","v":5}');
  return s;
});
attempt("parsed, optional", five, () => {
  const s: Maybe<never> = JSON.parse(five);
  return s;
});
attempt("parsed, no property", letter, () => {
  const s: Bare<never> = JSON.parse(letter);
  return s;
});
attempt("parsed list", `[{"matched":false},${five}]`, () => {
  const s: State<never>[] = JSON.parse(`[{"matched":false},${five}]`);
  return s;
});
// The values that belong there keep arriving.
const absent: Maybe<never> = JSON.parse('{"matched":false}');
const nothing: Null<never> = JSON.parse('{"k":"b","v":null}');
console.log(JSON.stringify(absent), JSON.stringify(nothing), nothing.v);
