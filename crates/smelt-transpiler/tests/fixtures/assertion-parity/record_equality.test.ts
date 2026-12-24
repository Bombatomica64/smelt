import { expect, test } from "vitest";
import { clone, defaultTo, entries, find } from "./record_equality";

const doubled = [{ a: (x: number): number => x + x }] as const;
test("T_record_copy_equals_dictionary_holding_functions", () => {
  const cloned = clone(doubled);
  expect(cloned).not.toBe(doubled);
  expect(cloned).toStrictEqual(doubled);
  expect(cloned[0].a(10)).toBe(20);
  expect(doubled[0].a).toBe(cloned[0].a);
});
test("F_record_copy_with_another_function", () => {
  const cloned = clone(doubled);
  expect(cloned).toStrictEqual([{ a: (x: number): number => x + x }]);
});
test("T_record_copy_is_compared_by_contents", () => {
  const list = [{ a: 1 }] as const;
  expect(clone(list)).toStrictEqual(list);
  expect(clone(list)).not.toStrictEqual([{ a: 2 }]);
});
test("F_record_copy_with_another_value", () => {
  const list = [{ a: 1 }] as const;
  expect(clone(list)).toStrictEqual([{ a: 2 }]);
});

test("T_nested_records_in_pairs", () => {
  const nested = { a: { b: { c: [{ d: true }, { d: false }] } } };
  expect(entries({ a: nested })).toStrictEqual([["a", nested]]);
});
test("F_nested_records_in_pairs", () => {
  const nested = { a: { b: { c: [{ d: true }, { d: false }] } } };
  const other = { a: { b: { c: [{ d: true }, { d: true }] } } };
  expect(entries({ a: nested })).toStrictEqual([["a", other]]);
});

test("T_record_that_may_be_absent", () => {
  expect(find([{ a: 1, b: 1 }, { a: 1, b: 2 }], ({ b }) => b === 2)).toStrictEqual({ a: 1, b: 2 });
});
test("F_record_that_may_be_absent", () => {
  expect(find([{ a: 1, b: 1 }, { a: 1, b: 2 }], ({ b }) => b === 2)).toStrictEqual({ a: 1, b: 3 });
});
test("F_record_that_is_absent", () => {
  expect(find([{ a: 1, b: 1 }], ({ b }) => b === 2)).toStrictEqual({ a: 1, b: 2 });
});

test("T_record_or_fallback_keeps_identity", () => {
  const data = { a: "a" } as { a: string } | undefined;
  expect(defaultTo(data, { a: "b" })).toBe(data);
  const fallback = { a: "b" };
  expect(defaultTo(undefined as { a: string } | undefined, fallback)).toBe(fallback);
});
test("F_record_or_fallback_is_another_object", () => {
  const data = { a: "a" } as { a: string } | undefined;
  expect(defaultTo(data, { a: "b" })).toBe({ a: "a" });
});

interface Job {
  run: () => number;
  label?: string;
}
const run = (): number => 1;
const jobs: Job[] = [{ run }];
test("T_lists_of_two_record_types_holding_functions", () => {
  const plain = [{ run }];
  expect(jobs).toEqual(plain);
});
test("F_lists_of_two_record_types_holding_functions", () => {
  const plain = [{ run: (): number => 2 }];
  expect(jobs).toEqual(plain);
});

type Found<A> = { kind: "some"; value: A } | { kind: "none" };
const label = <A>(found: Found<A>, text: (value: A) => string): Found<string> =>
  found.kind === "some" ? { kind: "some", value: text(found.value) } : found;
test("T_record_beside_a_union_of_records", () => {
  const input = { kind: "some" as const, value: 20 };
  const expected = { kind: "some" as const, value: "n20" };
  expect(label(input, (value) => `n${value}`)).toEqual(expected);
  expect(expected).toEqual(label(input, (value) => `n${value}`));
});
test("F_record_beside_a_union_of_records", () => {
  const input = { kind: "some" as const, value: 20 };
  const expected = { kind: "some" as const, value: "n21" };
  expect(label(input, (value) => `n${value}`)).toEqual(expected);
});
test("F_record_beside_the_other_arm", () => {
  const expected = { kind: "some" as const, value: "n20" };
  expect(label({ kind: "none" } as Found<number>, (value) => `n${value}`)).toEqual(expected);
});
