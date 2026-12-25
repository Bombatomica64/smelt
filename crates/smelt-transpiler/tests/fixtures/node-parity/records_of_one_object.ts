// One object under two record types: the arm a value is in follows what it holds.
const read = (
  pairs: [string, string][],
  key?: string,
  multiple?: boolean,
): string | undefined | Record<string, string> | string[] | Record<string, string[]> => {
  const results: Record<string, string> | Record<string, string[]> = {};
  for (const [name, value] of pairs) {
    if (multiple) {
      if (!(results[name] && Array.isArray(results[name]))) {
        results[name] = [];
      }
      (results[name] as string[]).push(value);
    } else {
      results[name] ??= value;
    }
  }
  return key ? results[key] : results;
};
const one = (pairs: [string, string][], key?: string): string | undefined | Record<string, string> =>
  read(pairs, key) as string | undefined | Record<string, string>;
const all = (pairs: [string, string][], key?: string): string[] | undefined | Record<string, string[]> =>
  read(pairs, key, true) as string[] | undefined | Record<string, string[]>;
const record = (pairs: [string, string][]): Record<string, string[]> => read(pairs, undefined, true) as Record<string, string[]>;

const pairs: [string, string][] = [["a", "1"], ["b", "2"], ["a", "3"]];
console.log(one(pairs), one(pairs, "a"), one(pairs, "z"), one([]));
console.log(all(pairs), all(pairs, "a"), all(pairs, "z"), all([]));
console.log(JSON.stringify(all(pairs)), JSON.stringify(all([])), JSON.stringify(one([])));
const seen: any = all(pairs);
console.log(seen.a.length, seen.b[0], Object.keys(seen).join());
const whole = record(pairs);
for (const name of Object.keys(whole)) {
  console.log(name, whole[name].map((text) => text.length).join("+"));
}
const none = record([]);
none.k = ["late"];
console.log(none, Object.keys(record([])).length);
const listed = all(pairs);
if (listed !== undefined && !Array.isArray(listed)) {
  console.log(listed.a.join("&"), "b" in listed);
}
const wide = read(pairs, undefined, true);
console.log(wide, typeof wide, String(wide));
