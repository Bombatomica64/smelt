import { useIt } from "./sees.ts";
console.log("m starts", useIt());
export let late: string;
export const fixed = "fixed";
export function hoisted() { return "h"; }
late = "assigned";
export const tail = () => late;
