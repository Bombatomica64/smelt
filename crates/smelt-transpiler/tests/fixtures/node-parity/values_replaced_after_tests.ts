// A call replaces a property after its test: what asks nothing of the type sees the new value.
type Held = string | number | symbol | string[];
type Box = { held: Held };
function replaced(box: Box, next: Held): string {
  const replace = (at: Box): void => {
    at.held = next;
  };
  if (typeof box.held === "object") {
    replace(box);
    return `${String(box.held)} ${Object.is(box.held, next)}`;
  }
  return "plain";
}
console.log(replaced({ held: ["a"] }, "text"), replaced({ held: ["a"] }, -0), replaced({ held: ["a"] }, Symbol("s")), replaced({ held: ["a"] }, ["b", "c"]));

// `Object.is` of two types that share no value is false, whatever either holds.
function sharing(list: string[] | undefined, count: number, text: string | null): boolean[] {
  return [Object.is(list, count), Object.is(count, list), Object.is(text, count), !Object.is(list, 0)];
}
console.log(sharing(["a"], 0, "0"), sharing(undefined, NaN, null));
function sharingAbsence(list: string[] | undefined, count: number | undefined, text: string | null | undefined): boolean[] {
  return [Object.is(list, count), Object.is(count, text), Object.is(text, list), !Object.is(list, text)];
}
console.log(sharingAbsence(undefined, undefined, null), sharingAbsence([], 0, "0"), sharingAbsence(undefined, 1, undefined));
