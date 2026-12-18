// Each block of a namespace is a scope: what a block does not export is its
// own, and another block may declare the same name.
export namespace Shared {
  const t = 100;
  export function first(): number { return t; }
}
export namespace Shared {
  const t = 200;
  export function second(): number { return t + Shared.first(); }
}
