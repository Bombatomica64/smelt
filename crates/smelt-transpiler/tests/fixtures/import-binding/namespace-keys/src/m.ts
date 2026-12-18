export namespace A.B {
  export let v = 1;
  export let w = 2;
  export function get(): number { return v + w; }
}
export namespace Cfg {
  export let level = 1;
  export function get(): number { return level; }
}
export namespace Shown { export const open = 1; }
