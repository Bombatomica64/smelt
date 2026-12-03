// `||` over an erased operand that may be nullish is a TRUTHINESS test: a
// present `''`, `0`, `false` or `NaN` selects the right operand, exactly like
// a missing one. Hono's pretty-json middleware relies on it for `?pretty`
// (the query value `''`).
const params: Record<string, string | undefined> = { pretty: '', name: 'x' };
function query(key: string): any {
  return params[key];
}
function flag(force: boolean | undefined, key: string): any {
  return force || query(key) || query(key) === '';
}
console.log(flag(undefined, 'pretty'), flag(undefined, 'name'), flag(undefined, 'missing'), flag(true, 'pretty'));
const values: any[] = [0, '', false, NaN, null, undefined, 'kept', 7, [], {}];
function pick(index: number): any {
  const maybe: any = values[index];
  const chosen: unknown = (maybe as unknown | undefined) || 'fallback';
  return chosen;
}
console.log(values.map((_, index) => JSON.stringify(pick(index))).join(' '));
// The same holds for a nullable union with a primitive arm: a present falsy
// arm selects the right operand.
function typedQuery(key: string): string | undefined {
  return params[key];
}
function typedFlag(force: boolean | undefined, key: string): boolean | string {
  return force || typedQuery(key) || typedQuery(key) === '';
}
console.log(typedFlag(undefined, 'pretty'), typedFlag(undefined, 'name'), typedFlag(false, 'missing'));
const counts: (number | string | undefined)[] = [0, 3, '', 'a', undefined];
console.log(counts.map(count => count || 'none').join(' '));
