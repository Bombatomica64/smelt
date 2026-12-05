// `JSON.stringify` of a statically typed value writes it from its own fields
// (`smelt_codegen_rust::json_typed`), without erasing it into an object first.
// Every line below is what Node prints; the generated program must match it.

interface Tag {
  name: string;
  weight: number;
}

interface Todo {
  id: number;
  title: string;
  done: boolean;
  owner: string | null;
  tags: Tag[];
  pair: [string, number];
  // Last: a record writes its keys in declaration order, and the spread below
  // adds `note` after the others, as Node orders it.
  note?: string;
}

// A record built field by field, as a repository maps a database row.
interface Row {
  id: number;
  title: string;
  done: boolean;
  createdAt: string;
  owner: string | null;
  due?: number;
}

function toRow(id: number, title: string, owner: string | null, due: number | undefined): Row {
  if (due === undefined) {
    return { id, title, done: id % 2 === 0, createdAt: "2026-12-04 10:00:00", owner };
  }
  return { id, title, done: id % 2 === 0, createdAt: "2026-12-04 10:00:00", owner, due };
}

// A type parameter reaches the same writer through its bound.
function encode<T>(value: T): string | undefined {
  return JSON.stringify(value);
}

const plain: Todo = {
  id: 1,
  title: "write the serializer",
  done: false,
  owner: null,
  tags: [{ name: "perf", weight: 0.5 }],
  pair: ["a", 2],
};
console.log(JSON.stringify(plain));

// Optional fields: present, absent, and present-but-undefined.
const noted: Todo = { ...plain, id: 2, note: "has a note", owner: "lorenzo" };
console.log(JSON.stringify(noted));
const cleared: Todo = { ...plain, id: 3, note: undefined };
console.log(JSON.stringify(cleared));

// Strings: escapes, control characters, non-ASCII, astral, lone surrogates.
const strings: Todo = {
  ...plain,
  title: "quote \" backslash \\ tab \t newline \n bell \u0007 del \u007f",
  owner: "é ü ß 中文 😀     </script>",
  tags: [
    { name: "\ud800", weight: 1 },
    { name: "x\udc00y", weight: 2 },
    { name: "􏿿", weight: 3 },
  ],
};
console.log(JSON.stringify(strings));

// Numbers: integral, -0, non-finite, exponents, fractions, large integers.
const numbers: number[] = [
  0, -0, 1, -1, 1.5, 0.1 + 0.2, 1 / 3, NaN, Infinity, -Infinity, 1e21, 1e-7,
  0.000001, 123456789012345680000, 2 ** 53, 2 ** 53 + 2, 9007199254740993, 1.5e300, -2.5e-300, 5e-324,
];
console.log(JSON.stringify(numbers));
const weights: Tag[] = [];
for (const weight of numbers) {
  weights.push({ name: `n${weights.length}`, weight });
}
console.log(JSON.stringify(weights));

// Arrays: empty, nested, of optionals (an absent element is `null`).
const empty: Tag[] = [];
console.log(JSON.stringify(empty));
const nested: number[][] = [[1, 2], [], [3]];
console.log(JSON.stringify(nested));
const sparse: (string | undefined)[] = ["a", undefined, "c"];
console.log(JSON.stringify(sparse));
const nullable: (number | null)[] = [1, null, 3];
console.log(JSON.stringify(nullable));
const todos: Todo[] = [plain, noted, cleared];
console.log(JSON.stringify(todos));

// Scalars at the top level, and an absent value.
const flag: boolean = true;
console.log(JSON.stringify(flag));
const text: string = "plain";
console.log(JSON.stringify(text));
const maybe: string | undefined = undefined;
console.log(JSON.stringify(maybe));
const missing: Todo | null = null;
console.log(JSON.stringify(missing));

// By-value records: a nullable field writes `null`, an absent optional one
// nothing; a list of them, and the same through `T`.
const rows: Row[] = [
  toRow(1, "first", null, undefined),
  toRow(2, "second \u{1F600} \ud800", "me", 7),
  toRow(3, "", "", -0),
];
console.log(JSON.stringify(rows[0]));
console.log(JSON.stringify(rows));
console.log(encode(rows));

// Generic: concrete records, lists and scalars through `T`.
console.log(encode(plain));
console.log(encode(todos));
console.log(encode(-0));
console.log(encode("\ud83d"));
