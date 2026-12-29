// Iterating an untyped value that is not iterable throws, `undefined` and `null` too.
function tried(name: string, run: () => void): void {
  try { run(); console.log(name, "ok"); } catch (error) { console.log(name, error instanceof TypeError); }
}
const untyped = (value: unknown): any => value;
for (const bad of [undefined, null, 5, {}, true]) {
  tried("for", () => { const held = untyped(bad); for (const item of held) console.log(item); });
  tried("spread", () => { const held = untyped(bad); console.log([...held]); });
  tried("pattern", () => { const held = untyped(bad); const [first] = held; console.log(first); });
  tried("rest", () => { const held = untyped(bad); const [...all] = held; console.log(all); });
  tried("assigned", () => { let first; [first] = untyped(bad); console.log(first); });
  tried("parameter", () => { const take = ([first]: any) => console.log(first); take(untyped(bad)); });
  tried("arguments", () => { const held = untyped(bad); console.log(Math.max(...held)); });
}
for (const good of [[1, 2], "ab", new Set([3]), new Map([[1, 2]])]) {
  tried("for", () => { for (const item of untyped(good)) console.log(item); });
  tried("pattern", () => { const [first, second = "none"] = untyped(good); console.log(first, second); });
  tried("optional", () => { const [first] = untyped(good) ?? []; console.log(first, [...(untyped(undefined) ?? [])]); });
}
