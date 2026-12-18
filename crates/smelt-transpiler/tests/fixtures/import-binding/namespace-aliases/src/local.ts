// `import y = A.x` copies a member that changes where the statement stands;
// an alias of a namespace, a class or a constant names it.
export namespace Counter {
  export let x = 1;
  export function set(v: number): void { x = v; }
}
export namespace Copies { export import y = Counter.x; }
import z = Counter.x;
export function copies(): string {
  Counter.set(5);
  return [Counter.x, Copies.y, z].join(" ");
}

namespace Shapes { export const sides = 4; }
export namespace Uses { import S = Shapes; export const n = S.sides; }

// A class read through its namespace in a later block is the class.
export namespace NS { export class Box { v = 2; } }
export namespace NS { export const Alias = NS.Box; }
