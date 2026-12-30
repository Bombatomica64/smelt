// A generic record with an optional function property is the same object at
// other type arguments, also where the program asks which keys it has: a key
// that is absent, a key holding `undefined` and a function stay what they are.

interface Hook<T> {
  name: string;
  hit?: (x: T) => boolean;
  held?: T;
}

const kept: Hook<unknown>[] = [];

function keep<T>(hook: Hook<T>): Hook<T> {
  kept.push(hook as Hook<unknown>);
  return hook;
}

function state(hook: Hook<unknown>): string {
  if (!("hit" in hook)) return `${hook.name} absent ${"held" in hook}`;
  return `${hook.name} ${hook.hit === undefined ? "undefined" : hook.hit(4)} ${"held" in hook}`;
}

const full: Hook<number> = keep({ name: "full", hit: (x: number) => x > 3, held: 1 });
const none: Hook<number> = keep({ name: "none" });
const gone: Hook<number> = keep({ name: "gone", hit: undefined });
for (const hook of kept) console.log(state(hook));

full.hit = (x: number) => x > 5;
none.hit = (x: number) => x === 4;
delete gone.hit;
for (const hook of kept) console.log(state(hook));

kept[0].hit = (x: unknown) => x === 7;
kept[1].hit = undefined;
delete kept[1].held;
kept[2].held = 9;
console.log(full.hit(7), full.hit(8), "hit" in none, none.hit === undefined);
console.log("hit" in gone, gone.held);
for (const hook of kept) console.log(state(hook), Object.keys(hook).join());
