import { dispatch } from "./run.ts";
export function keep<T, S extends T>(items: readonly T[], test: (v: T) => v is S): S[];
export function keep<T>(items: readonly T[], test: (v: T) => boolean): T[];
export function keep(...given: readonly unknown[]): unknown { return dispatch(keepImpl, given); }
function keepImpl<T, S extends T>(items: readonly T[], test: (v: T) => v is S): S[] {
  const out: S[] = [];
  for (const item of items) if (test(item)) out.push(item);
  return out;
}
