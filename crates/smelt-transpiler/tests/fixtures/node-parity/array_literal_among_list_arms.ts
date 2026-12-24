// An array literal in a slot whose type has several list arms keeps the type
// its own elements have: `1` is a number whichever arm is listed first.
type Indexes = Record<string, number>;
type Params = Record<string, string>;
type Found<T> = [[T, Indexes][], string[]] | [[T, Params][]];
class Router<T> {
  routes: [T, Indexes][] = [];
  add(route: T, at: number): void { this.routes.push([route, { id: at }]); }
  match(): Found<T> { return [this.routes, ["", "1"]]; }
}
const router = new Router<string>();
router.add("get post", 1);
// The element of a union of tuples is a union of what each tuple holds there.
let [res, stash] = router.match();
console.log(JSON.stringify(res), JSON.stringify(stash));
res = [["get post", { id: 2 }]];
console.log(JSON.stringify(res));
res = [["get post", { id: "2" }]];
console.log(JSON.stringify(res));

type Lists = [string, Indexes][] | [string, Params][] | string[] | undefined;
function show(lists: Lists): string { return JSON.stringify(lists) ?? "none"; }
console.log(show([["a", { id: 1 }]]), show([["a", { id: "1" }]]), show(["a"]), show([]), show(undefined));
type Records = { v: number }[] | { v: string }[] | undefined;
const numbers: Records = [{ v: 1 }];
const texts: Records = [{ v: "1" }];
console.log(JSON.stringify(numbers), JSON.stringify(texts));
