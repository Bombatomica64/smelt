// Method decorators fill a table that is read after the class.
type Handler = (path: string) => string;
const routes = new Map<string, Handler>();
function get(path: string) {
  return (value: Handler, context: ClassMethodDecoratorContext): void => { routes.set(path, value); };
}
class Api {
  @get("/x") x(path: string): string { return `x:${path}`; }
  @get("/y") y(path: string): string { return `y:${path}`; }
  @get("/z") delete(path: string): string { return `delete:${path}`; }
}
const api = new Api();
for (const [path, handler] of routes) console.log(path, handler.call(api, path));
console.log(api.delete("/own"));
export {};
