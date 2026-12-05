// The permissive direction of `type_param_reaches_rust` (#645): a union
// return that structures the type parameter (`T[] | string`) is a return Rust
// reads `T` in, so a body that erases an unrelated value still returns its
// own list typed: the same list the caller passed, not a recovered copy.

function listOrNote<T>(items: T[], raw: string): T[] | string {
  const note = JSON.parse(raw) as any;
  if (note === 0) return items;
  return String(note);
}
const nums = [1, 2];
const got = listOrNote(nums, "0");
if (typeof got !== "string") { got.push(3); console.log(got === nums, nums.length); }
console.log(listOrNote(nums, '"text"'));
