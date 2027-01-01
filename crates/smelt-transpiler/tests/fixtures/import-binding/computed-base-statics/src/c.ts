import { show } from "./b.ts";

export function of(n: number) {
  return class { static size = n; };
}
export function later(): string {
  return show();
}
