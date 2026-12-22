// A documented Smelt divergence, not a Node parity case: Node prints `5 5!`.
// The field holds a number where TypeScript declares `label: string`, and the
// typed binding converts it to that type: a union value in an arm the target
// excludes throws a catchable `TypeError` (accepted by Lorenzo on 2026-12-22).

const target = { label: "x", n: 1 };
Object.assign(target, { label: 5 });
try {
  const text: string = target.label;
  console.log(text, text + "!");
} catch (error) {
  console.log("threw", error instanceof TypeError, (error as Error).message);
}
