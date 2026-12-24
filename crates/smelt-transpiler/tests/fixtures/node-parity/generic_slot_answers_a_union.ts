// A function stored in a field of a generic class, whose result is a union of
// containers of `T`: read off an instance, called, bound and passed on.
type Index = Record<string, number>;
type Params = Record<string, string>;
type Result<T> = [[T, Index][], string[]] | [[T, Params][]];
function lookup<R extends Router<T>, T>(this: R, path: string): Result<T> {
  this.calls += 1;
  return path === "/" ? [this.routes.map((r): [T, Params] => [r, { path }])] : [this.routes.map((r): [T, Index] => [r, { id: 1 }]), ["", path]];
}
class Router<T> {
  routes: T[] = [];
  calls = 0;
  lookup: typeof lookup<Router<T>, T> = lookup;
  add(route: T): void { this.routes.push(route); }
}
const router = new Router<string>();
router.add("a");
router.add("b");
const [res, stash] = router.lookup("/x/7");
console.log(JSON.stringify(res), stash?.[1], res.length);
const bound = router.lookup.bind(router);
console.log(JSON.stringify(bound("/")), router.calls);
const numbers = new Router<number>();
numbers.add(4);
const found = numbers.lookup("/y");
console.log(found[0][0][0] + 1, numbers.calls);
