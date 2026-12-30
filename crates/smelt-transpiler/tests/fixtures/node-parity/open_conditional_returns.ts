export {};
type Head<S extends string> = S extends `${infer H} ${string}` ? [H, ...string[]] : [S];
function words<S extends string>(text: S): string extends S ? string[] : Head<S> {
  const found: string[] = text.split(" ");
  // @ts-expect-error the body cannot prove the open return
  return found;
}
const plain: string = ["a b", "c"].join(" ");
console.log(words(plain), words(plain).length, words("x y")[0]);
// At a union the condition is asked of each member.
const either: string | "a" = plain.length > 2 ? "a" : plain;
console.log(words<string | "a">(either).map((word) => word.toUpperCase()));

const arrow = <S extends string>(text: S): string extends S ? string[] : Head<S> => {
  const found: string[] = text.split(" ");
  // @ts-expect-error the body cannot prove the open return
  return found;
};
console.log(arrow(plain), arrow("x y"));

type Path<S extends string> = S extends `${infer A}.${infer B}` ? [...Path<A>, ...Path<B>]
  : S extends `${infer N extends number}` ? [N] : [S];
function path<S extends string>(text: S): Path<S> {
  const found: (string | number)[] = [];
  for (const part of text.split(".")) found.push(/^\d+$/.test(part) ? Number(part) : part);
  // @ts-expect-error the body cannot prove the open return
  return found;
}
console.log(path("a.1.b"), path("a.1.b")[1] + 1);
const [first, second] = path("k.7");
console.log(first.length, second * 2);

type Kind<V> = V extends string ? string : number;
function size<V extends string | number>(value: V): Kind<V> {
  const found: string | number = typeof value === "string" ? value + "!" : 1;
  // @ts-expect-error the body cannot prove the open return
  return found;
}
// At `never` the condition has no branch at all.
function none(): never { throw new Error("none"); }
console.log(size("a"), size(4), size("a" as string | number));
try { size(none()); } catch (error) { console.log((error as Error).message); }
