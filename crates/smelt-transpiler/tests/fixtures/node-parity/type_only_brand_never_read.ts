// Decision G: a class intersected with a type-only brand that the program
// never reads lowers to the class. The brand's members exist only for type
// inference (hono's `Response & TypedResponse<T>`); at run time the value is
// the class instance an `as` cast labelled.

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

// A modeled host class with an object-literal brand, named by an alias as
// hono's `JSONRespondReturn<T, U>` is.
type Typed<T> = { _data: T; _format: "json" };
type JsonResponse<T> = Response & Typed<T>;

function respond<T>(value: T): JsonResponse<T> {
  return new Response(JSON.stringify(value), {
    status: 201,
    headers: { "content-type": "application/json" },
  }) as JsonResponse<T>;
}

const r = reply({ id: 1, tags: ["a", "b"] }, 200);
console.log(r.describe(), r.body, r.status);
// Enumeration sees the instance's own keys: no brand key is ever produced.
console.log(r instanceof Reply, Object.keys(r).join(","), JSON.stringify(r));
const replies: Reply[] = [r, reply(null, 404)];
for (const each of replies) {
  console.log(each.describe());
}
r.status = 202;
console.log(r.describe());

const res = respond([1, 2, 3]);
console.log(res.status, res.headers.get("content-type"));
res.text().then((text) => console.log("body", text));
