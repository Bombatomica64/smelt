// Lists whose elements are functions, or tuples and lists holding functions,
// passed to generics that keep their type parameter erased: each callee reads
// a `T` into a template string.
type Handler = (n: number) => number;
type Route = [Handler, string];

function keep<T>(items: T[]): () => number {
  void `${items[0]}`;
  return () => items.length;
}
function add<T>(items: T[], extra: T): number {
  void `${extra}`;
  items.push(extra);
  return items.length;
}
function same<T>(items: T[]): T[] {
  void `${items[0]}`;
  return items;
}
function last<T>(items: T[]): T {
  void `${items[0]}`;
  return items[items.length - 1];
}
function has<T>(items: T[], item: T): boolean {
  void `${item}`;
  return items.indexOf(item) >= 0;
}
function flip<T>(items: T[]): void {
  void `${items[0]}`;
  items.reverse();
}
function smuggle<T>(items: T[]): number {
  const loose: unknown[] = items;
  loose.push((n: number) => n - 1);
  return items.length;
}

const double: Handler = (n) => n * 2;
const triple: Handler = (n) => n * 3;

const handlers: Handler[] = [double];
const size = keep(handlers);
handlers.push((n) => n + 1);
console.log("held, caller pushes", size(), handlers.length);
console.log("callee pushes", add(handlers, triple), handlers.length, handlers[2] === triple, handlers[2](5));
console.log("same array", same(handlers) === handlers, last(handlers) === triple, has(handlers, double));
flip(handlers);
console.log("reversed", handlers[0] === triple, handlers[2] === double, handlers.map((h) => h(10)).join(","));
console.log("written by erased code", smuggle(handlers), handlers.length, handlers[3](10));

const routes: Route[] = [[double, "a"]];
const routeCount = keep(routes);
routes.push([triple, "b"]);
console.log("tuples, caller pushes", routeCount(), routes.length);
console.log("tuples, callee pushes", add(routes, [double, "c"]), routes.length, routes[2][0] === double, routes[2][0](4), routes[2][1]);

const groups: Handler[][] = [[double]];
const groupCount = keep(groups);
add(groups, [triple, double]);
console.log("nested lists", groupCount(), groups.length, groups[1][0] === triple, groups[1][1](7));

const log: string[] = [];
const effects: ((name: string, at?: number) => void)[] = [];
add(effects, (name, at) => { log.push(name + (at ?? "none")); });
effects[0]("x");
effects[0]("y", 2);
console.log("optional parameter", effects.length, log.join(","));

const failing: (() => string)[] = [];
add(failing, () => { throw new Error("from the list"); });
try {
  failing[0]();
} catch (error) {
  console.log("throws", (error as Error).message);
}
