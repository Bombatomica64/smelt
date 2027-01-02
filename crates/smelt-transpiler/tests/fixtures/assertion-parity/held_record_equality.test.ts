// Records held by a union, an optional or a list, compared by `toEqual` with literals
// that have other keys: a key the type does not declare still counts.
import { expect, test } from "vitest";
type Pair = { n: number | undefined; s: string | undefined };
type Other = { k: string };
const pair = (n?: number, s?: string): Pair => ({ n, s });
function mixed(i: number): Pair | number | string | undefined {
  if (i === 0) {
    return undefined;
  }
  if (i === 1) {
    return 1;
  }
  if (i === 2) {
    return "other";
  }
  return { n: undefined, s: "str" };
}
function either(i: number): Pair | Other {
  return i === 0 ? { k: "x" } : { n: i, s: undefined };
}
function maybe(i: number): Pair | undefined {
  return i === 0 ? undefined : { n: i, s: undefined };
}
test("T_mixed_literal_undeclared_undefined", () => {
  expect(mixed(3)).toEqual({ a: undefined, s: "str" });
});
test("T_mixed_literal_declared", () => {
  expect(mixed(3)).toEqual({ n: undefined, s: "str" });
});
test("T_mixed_literal_missing", () => {
  expect(mixed(3)).toEqual({ s: "str" });
});
test("F_mixed_literal_undeclared_value", () => {
  expect(mixed(3)).toEqual({ a: 1, s: "str" });
});
test("F_mixed_literal_other_value", () => {
  expect(mixed(3)).toEqual({ n: 2, s: "str" });
});
test("T_mixed_string", () => {
  expect(mixed(2)).toEqual("other");
});
test("T_mixed_number", () => {
  expect(mixed(1)).toEqual(1);
});
test("T_mixed_undefined", () => {
  expect(mixed(0)).toEqual(undefined);
});
test("F_mixed_absent_literal", () => {
  expect(mixed(0)).toEqual({ s: "str" });
});
test("T_mixed_mixed", () => {
  expect(mixed(3)).toEqual(mixed(4));
});
test("T_either_either", () => {
  expect(either(1)).toEqual(either(1));
});
test("F_either_either", () => {
  expect(either(1)).toEqual(either(2));
});
test("T_either_literal_undeclared_undefined", () => {
  expect(either(0)).toEqual({ k: "x", z: undefined });
});
test("F_either_literal_undeclared_value", () => {
  expect(either(0)).toEqual({ k: "x", z: 1 });
});
test("T_maybe_literal_undeclared_undefined", () => {
  expect(maybe(1)).toEqual({ n: 1, z: undefined });
});
test("F_maybe_literal_undeclared_value", () => {
  expect(maybe(1)).toEqual({ n: 1, z: 1 });
});
test("T_maybe_missing", () => {
  expect(maybe(1)).toEqual({ n: 1 });
});
test("T_pair_undeclared_undefined", () => {
  expect(pair(1)).toEqual({ n: 1, z: undefined });
});
test("F_pair_undeclared_value", () => {
  expect(pair(1)).toEqual({ n: 1, z: 2 });
});
test("T_pair_missing", () => {
  expect(pair(1)).toEqual({ n: 1 });
});
test("F_list_undeclared_value", () => {
  expect([pair(1)]).toEqual([{ n: 1, z: 2 }]);
});
test("T_list_missing", () => {
  expect([pair(1)]).toEqual([{ n: 1 }]);
});
test("T_list_mixed", () => {
  expect([mixed(3), mixed(1)]).toEqual([{ a: undefined, s: "str" }, 1]);
});
test("F_list_mixed", () => {
  expect([mixed(3), mixed(1)]).toEqual([{ a: 1, s: "str" }, 1]);
});
test("T_strict_mixed", () => {
  expect(mixed(3)).toStrictEqual({ n: undefined, s: "str" });
});
test("F_strict_mixed_undeclared_undefined", () => {
  expect(mixed(3)).toStrictEqual({ n: undefined, s: "str", a: undefined });
});
test("F_strict_mixed_missing", () => {
  expect(mixed(3)).toStrictEqual({ s: "str" });
});
test("T_nested_mixed", () => {
  expect({ v: mixed(3) }).toEqual({ v: { a: undefined, s: "str" } });
});
test("F_nested_mixed", () => {
  expect({ v: mixed(3) }).toEqual({ v: { a: 1, s: "str" } });
});
