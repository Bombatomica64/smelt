import { purry } from "./purry.ts";

export function add(value: number, addend: number): number;
export function add(addend: number): (value: number) => number;
export function add(...args: readonly unknown[]): unknown {
  return purry(addImplementation, args);
}

const addImplementation = (value: number, addend: number): number =>
  value + addend;

export function repeat(text: string, times: number): string;
export function repeat(times: number): (text: string) => string;
export function repeat(...args: readonly unknown[]): unknown {
  return purry(repeatImplementation, args);
}

function repeatImplementation(text: string, times: number): string {
  let out = "";
  for (let i = 0; i < times; i += 1) {
    out += text;
  }
  return out;
}

// The implementation branches on its own argument count, without a helper.
export function scale(value: number, factor: number): number;
export function scale(factor: number): (value: number) => number;
export function scale(...args: readonly unknown[]): unknown {
  if (args.length === 2) {
    return (args[0] as number) * (args[1] as number);
  }
  return (value: number) => value * (args[0] as number);
}
