# Gaps in a list

Status: decided by the project owner on 2026-12-23. Smelt differs from Node here on purpose.

JavaScript lets a write leave empty slots in an array: `xs[5] = v` on a list of two, or `xs.length = 6`. An empty slot
reads as `undefined`, some methods skip it and others do not. A typed list is a `Vec<T>`, which has no value for such
a slot, and a hand port would not add one. Writing out of bounds is an error in Rust, so it is one here.

**A write that would leave a gap in a typed list throws a `RangeError`.** This holds for every element type, `number`
and a type parameter included.

| Write, on a list of 2 | Result |
| --- | --- |
| `xs[1] = v` | writes the element |
| `xs[2] = v` | appends |
| `xs[3] = v` | `RangeError: Index 3 is out of bounds for an array of length 2` |
| `xs.length = 1` | shortens the list |
| `xs.length = 3` | `RangeError: Length 3 is out of bounds for an array of length 2` |

A `catch` receives the error like any other, and the list is unchanged. The assigned value is evaluated first.

Not covered by the rule:

- **`new Array(n)`** makes a list of `n` elements to fill in, in any order. A length that is no array length throws
  `RangeError: Invalid array length`, as in Node.
- **A list of `unknown` or `any`** holds `undefined` itself, so an index past its end fills the slots between.
- **Reads** past the end are unchanged (`null-and-undefined.md`, "Open").
