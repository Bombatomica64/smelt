// Decision G through generics and aliases: a brand alias over a type
// parameter, an alias of an alias, an interface brand extending another, a
// generic class, and a generic function passing the branded value on. Each
// intersection lowers to its class.

class Box<T> {
  constructor(public value: T) {}

  map<U>(f: (value: T) => U): Box<U> {
    return new Box(f(this.value));
  }
}

class Reply {
  constructor(
    public body: string,
    public status: number,
  ) {}
}

type Brand<T> = { readonly __brand: T };
type JsonReply<T> = Reply & Brand<T>;
type ApiReply<T> = JsonReply<T>;

interface Tag<T> {
  readonly __tag: T;
}
interface Checked<T> extends Tag<T> {
  readonly __checked: true;
}

function json<T>(value: T): ApiReply<T> {
  return new Reply(JSON.stringify(value), 200) as ApiReply<T>;
}

function boxed<T>(value: T): Box<T> & Checked<T> {
  return new Box(value) as Box<T> & Checked<T>;
}

function statusOf<T>(reply: JsonReply<T>): number {
  return reply.status;
}

function first<R extends Reply>(replies: R[]): R {
  return replies[0];
}

const a = json({ ok: true });
const b: ApiReply<number[]> = json([1, 2]);
console.log(a.body, statusOf(a), first([b, b]).body);
const n = boxed(20).map((v) => v + 1);
console.log(n.value, boxed("s").value.length);
