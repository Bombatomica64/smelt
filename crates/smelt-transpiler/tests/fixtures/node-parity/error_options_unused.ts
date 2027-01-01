class Plain extends Error {}
class Deep extends Plain {}
class Point { constructor(readonly x: number, readonly y: number) {} }
class Far extends Point {}
function check(path: string): string {
  if (path === "") throw new Plain();
  if (path === "/") throw new Deep("root");
  return path;
}
for (const path of ["a", "", "/"]) {
  try { console.log(check(path)); } catch (e) {
    if (e instanceof Deep) console.log("deep", e.message, e.name);
    else if (e instanceof Error) console.log("plain", `${e.name}[${e.message}]`, "cause" in e, e.cause);
  }
}
console.log(new Far(1, 2).x, new RegExp("a", "g").flags);
console.log(new Error("own", { cause: 1 }).cause, new Map<string, number>([["k", 2]]).get("k"));
