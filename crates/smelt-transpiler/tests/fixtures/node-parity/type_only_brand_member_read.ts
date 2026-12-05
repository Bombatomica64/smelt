// Decision G, negative side: a brand member some code reads (`x.__payload`,
// `"__code" in x`) is observable, so the intersection keeps its fallback
// lowering. JavaScript answers `undefined`/`false` for the read, since
// no value ever carries the member, and so must the generated program.

class Reply {
  constructor(
    public body: string,
    public status: number,
  ) {}

  describe(): string {
    return `${this.status} ${this.body}`;
  }
}

type Branded<T> = { readonly __payload: T; readonly __code: number };

function reply<T>(value: T, status: number): Reply & Branded<T> {
  return new Reply(JSON.stringify(value), status) as Reply & Branded<T>;
}

function payloadOf<T>(branded: Reply & Branded<T>): T {
  return branded.__payload;
}

const r = reply({ id: 1 }, 200);
console.log(r.describe(), r.body, r.status);
console.log(String(payloadOf(r)), "__code" in r, Object.keys(r).join(","));
