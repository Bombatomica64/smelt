function pick(which: number): string | Blob | null {
  return which === 0 ? "100%s" : which === 1 ? new Blob(["hello"], { type: "text/plain" }) : null;
}
function maybe(which: number): Blob | undefined { return which === 1 ? new Blob(["abc"]) : undefined; }
for (const which of [0, 1, 2]) {
  const value = pick(which);
  console.log(value, value, maybe(which));
  console.log(value, "after", which);
  console.log(`%s|${"%o"}`, value, maybe(which));
  console.log("%d %j", which, maybe(which));
}
const all: (string | Blob | null)[] = [pick(0), pick(1), pick(2)];
console.log(...all);
