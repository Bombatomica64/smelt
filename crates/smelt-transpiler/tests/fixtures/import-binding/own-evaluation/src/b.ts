import one, { A, K } from "./a.ts";

export function show(): void {
  console.log(K, A.n);
}

export function callDefault(): number {
  return one();
}
