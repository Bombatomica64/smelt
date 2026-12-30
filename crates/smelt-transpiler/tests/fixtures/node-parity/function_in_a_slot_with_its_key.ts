// A function put into a slot of a generic record whose key the program looks for is
// the caller's function, however the record is made.
interface Hook<T> {
  name: string;
  hit?: (x: T) => boolean;
}
interface Bare {
  name: string;
  hit?: (x: number) => boolean;
}
interface Plain {
  name: string;
  hit: (x: number) => boolean;
}
const kept: Hook<unknown>[] = [];
function keep<T>(hook: Hook<T>): Hook<T> {
  kept.push(hook as Hook<unknown>);
  return hook;
}
function show(hook: Hook<number>): string {
  return `${hook.name} ${"hit" in hook} ${hook.hit ? hook.hit(4) : "none"}`;
}
const over = (x: number) => x > 3;

const literal: Hook<number> = { name: "literal", hit: over };
const missing: Hook<number> = { name: "missing", hit: undefined };
console.log(show(literal), literal.hit === over, show(missing));

const spread: Hook<number> = { ...literal, name: "spread" };
const given: Hook<number> = { ...missing, name: "given", hit: over };
console.log(show(spread), spread.hit === over, show(given), given.hit === over);

const bare: Bare = { name: "bare", hit: over };
const fromBare: Hook<number> = { ...bare };
const toBare: Bare = { ...literal, name: "to bare" };
console.log(show(fromBare), fromBare.hit === over, toBare.hit?.(3), toBare.hit === over);

const plain: Plain = { name: "plain", hit: over };
const seen: Hook<number> = plain;
const copied: Hook<number> = { ...plain, name: "copied" };
console.log(show(seen), seen.hit === over, show(copied), copied.hit === over);

const parts: Record<string, any> = { name: "parts", hit: over };
const built = parts as Hook<number>;
console.log(show(built), "hit" in built);

for (const hook of [literal, spread, fromBare]) keep(hook);
console.log(kept.map((hook) => `${hook.name} ${hook.hit?.(9)} ${"hit" in hook}`).join());
delete literal.hit;
console.log(show(literal), "hit" in kept[0]);
literal.hit = (x) => x < 0;
console.log(show(literal), kept[0].hit?.(-1));
