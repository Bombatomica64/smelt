// Class instances listed in a literal that a generic class is built from.
interface Router<T> { name: string; add(path: string, handler: T): void; match(path: string): T[]; }
class First<T> implements Router<T> { name = "First"; items: [string, T][] = []; add(path: string, handler: T): void { this.items.push([path, handler]); } match(path: string): T[] { return this.items.filter((i) => i[0] === path).map((i) => i[1]); } }
class Every<T> implements Router<T> { name = "Every"; items: T[] = []; add(_path: string, handler: T): void { this.items.push(handler); } match(_path: string): T[] { return this.items; } }
class Smart<T> implements Router<T> {
  name = "Smart"; routers: Router<T>[] = [];
  constructor(init: { routers: Router<T>[] }) { this.routers = init.routers; }
  add(path: string, handler: T): void { for (const r of this.routers) r.add(path, handler); }
  match(path: string): T[] { return this.routers[0].match(path); }
}
class App { router: Router<unknown>; constructor(options: { router?: Router<unknown> } = {}) { this.router = options.router ?? new Smart({ routers: [new First(), new Every()] }); } }
const app = new App();
app.router.add("/x", "one"); app.router.add("/y", 2);
console.log(app.router.name, app.router.match("/x").length, app.router.match("/y")[0]);
function sizes(): string { const smart = new Smart({ routers: [new First(), new Every()] }); smart.add("/a", 1); return `${smart.routers.length} ${smart.routers[1].name} ${smart.routers[1].match("").length}`; }
console.log(sizes());
