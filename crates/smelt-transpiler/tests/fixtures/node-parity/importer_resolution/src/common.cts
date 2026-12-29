import dual = require("dual");

const required = dual.answer * 2;
const imported = async (): Promise<string> => (await import("dual")).answer.toLowerCase();
export = { required, imported };
