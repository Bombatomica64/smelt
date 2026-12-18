export class Box { constructor(public v: number) {} }
export let obj: { v: number } = { v: 1 };
export let arr: number[] = [1];
export let inst: Box = new Box(1);
export let fn: () => number = () => 1;
export let str: string = "a";
export let opt: number | undefined = undefined as number | undefined;
export let union: string | number = "s" as string | number;
export function bump(): void { obj = { v: 99 }; arr = [9, 9]; inst = new Box(99); fn = () => 99; str = "z"; opt = 5; union = 7; }
