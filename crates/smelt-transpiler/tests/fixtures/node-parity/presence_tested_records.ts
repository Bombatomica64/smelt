// A record parameter whose body tests that it is there can be handed an absent
// value, which the test then sees.
const NONE = null as unknown as Record<string, string>;

const invert = (obj: Record<string, string>): Record<string, string> => {
  if (!obj) return {};
  const out: Record<string, string> = {};
  for (const key of Object.keys(obj)) {
    out[obj[key]] = key;
  }
  return out;
};
console.log(JSON.stringify(invert(NONE)), JSON.stringify(invert({ a: "b" })));

function size(obj: Record<string, number>): number {
  if (obj == null) {
    return -1;
  }
  return Object.keys(obj).length;
}
console.log(size(null as any), size(undefined as any), size({ x: 1 }), size({}));

// A read outside the test fails as Node's does.
function first(obj: Record<string, number>, guard: boolean): string {
  if (guard && !obj) {
    return "none";
  }
  return Object.keys(obj)[0] ?? "empty";
}
console.log(first(null as any, true), first({ y: 2 }, true), first({}, false));
try {
  console.log(first(null as any, false));
} catch (error) {
  console.log(error instanceof TypeError);
}
