declare global { interface Mine { g: number } }
interface Mine { l: string }
const m: Mine = { l: "local" };
export const mine = m.l;
