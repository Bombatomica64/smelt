export class Context<E = string> {
  constructor(public env: E, public path: string) {}
  text(body: string): string { return `${this.path}:${body}`; }
}
export type Handler<E> = (context: Context<E>) => string;
export interface Route<E> {
  (path: string, handler: Handler<E>): string;
  (handler: Handler<E>): number;
}
export class App<E = string> {
  get: Route<E>;
  constructor(env: E) {
    this.get = ((first: string | Handler<E>, handler?: Handler<E>): string | number => {
      if (typeof first === "string") return handler ? handler(new Context(env, first)) : "";
      return first(new Context(env, "*")).length;
    }) as Route<E>;
  }
}
