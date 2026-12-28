declare global { interface String { loud(): string } }
String.prototype.loud = function () { return this.toUpperCase(); };
export const ready = true;
