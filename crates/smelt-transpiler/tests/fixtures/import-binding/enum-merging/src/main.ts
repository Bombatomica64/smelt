import { E } from "./e.ts";

enum F { X = 3, Y }
enum F { Z = X + 10, W = Y * 2 }

function name(f: F): string {
  return F[f];
}

console.log(E.A, E.B, E[0], E[1], E.C, E.D);
console.log(F.X, F.Y, F.Z, F.W, F[3], name(F.Z), Object.keys(F).join(","));
