// Nothing in this module writes `n` or `level`; importers do.
export namespace Counter {
  export let n = 0;
  export function bump(): number { return n + 1; }
}
export function level(): number { return level.value; }
export namespace level { export let value = 1; }
