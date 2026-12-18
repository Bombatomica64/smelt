import type { Registrar } from "./types.ts";

class Base {
  names: string[] = [];
  register: Registrar;

  constructor() {
    this.register = (...items: (string | number)[]) => this.add(items) as any;
  }

  add(items: (string | number)[]): this {
    this.names.push(items.join("+"));
    return this;
  }

  list(): string {
    return this.names.join(",");
  }
}

export { Base as Alias };
