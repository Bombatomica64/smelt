var __esDecorate = (this && this.__esDecorate) || function (ctor, descriptorIn, decorators, contextIn, initializers, extraInitializers) {
    function accept(f) { if (f !== void 0 && typeof f !== "function") throw new TypeError("Function expected"); return f; }
    var kind = contextIn.kind, key = kind === "getter" ? "get" : kind === "setter" ? "set" : "value";
    var target = !descriptorIn && ctor ? contextIn["static"] ? ctor : ctor.prototype : null;
    var descriptor = descriptorIn || (target ? Object.getOwnPropertyDescriptor(target, contextIn.name) : {});
    var _, done = false;
    for (var i = decorators.length - 1; i >= 0; i--) {
        var context = {};
        for (var p in contextIn) context[p] = p === "access" ? {} : contextIn[p];
        for (var p in contextIn.access) context.access[p] = contextIn.access[p];
        context.addInitializer = function (f) { if (done) throw new TypeError("Cannot add initializers after decoration has completed"); extraInitializers.push(accept(f || null)); };
        var result = (0, decorators[i])(kind === "accessor" ? { get: descriptor.get, set: descriptor.set } : descriptor[key], context);
        if (kind === "accessor") {
            if (result === void 0) continue;
            if (result === null || typeof result !== "object") throw new TypeError("Object expected");
            if (_ = accept(result.get)) descriptor.get = _;
            if (_ = accept(result.set)) descriptor.set = _;
            if (_ = accept(result.init)) initializers.unshift(_);
        }
        else if (_ = accept(result)) {
            if (kind === "field") initializers.unshift(_);
            else descriptor[key] = _;
        }
    }
    if (target) Object.defineProperty(target, contextIn.name, descriptor);
    done = true;
};
var __runInitializers = (this && this.__runInitializers) || function (thisArg, initializers, value) {
    var useValue = arguments.length > 2;
    for (var i = 0; i < initializers.length; i++) {
        value = useValue ? initializers[i].call(thisArg, value) : initializers[i].call(thisArg);
    }
    return useValue ? value : void 0;
};
function upper(_value, context) {
    return function (value) { return `${this.name}:${String(context.name)}:${value}`; };
}
function lazy(make) { return function (_value, _context) { return (_old) => make(); }; }
let Person = (() => {
    let _title_decorators;
    let _title_initializers = [];
    let _title_extraInitializers = [];
    let _list_decorators;
    let _list_initializers = [];
    let _list_extraInitializers = [];
    let _opts_decorators;
    let _opts_initializers = [];
    let _opts_extraInitializers = [];
    return class Person {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _title_decorators = [upper];
            _list_decorators = [lazy(() => [1, 2])];
            _opts_decorators = [lazy(() => ({ deep: { x: 1 } }))];
            __esDecorate(null, null, _title_decorators, { kind: "field", name: "title", static: false, private: false, access: { has: obj => "title" in obj, get: obj => obj.title, set: (obj, value) => { obj.title = value; } }, metadata: _metadata }, _title_initializers, _title_extraInitializers);
            __esDecorate(null, null, _list_decorators, { kind: "field", name: "list", static: false, private: false, access: { has: obj => "list" in obj, get: obj => obj.list, set: (obj, value) => { obj.list = value; } }, metadata: _metadata }, _list_initializers, _list_extraInitializers);
            __esDecorate(null, null, _opts_decorators, { kind: "field", name: "opts", static: false, private: false, access: { has: obj => "opts" in obj, get: obj => obj.opts, set: (obj, value) => { obj.opts = value; } }, metadata: _metadata }, _opts_initializers, _opts_extraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        name = "ada";
        title = __runInitializers(this, _title_initializers, "dr");
        list = (__runInitializers(this, _title_extraInitializers), __runInitializers(this, _list_initializers, void 0));
        opts = (__runInitializers(this, _list_extraInitializers), __runInitializers(this, _opts_initializers, void 0));
        constructor() {
            __runInitializers(this, _opts_extraInitializers);
        }
    };
})();
const p = new Person();
console.log(p.title, p.list?.length, p.opts?.deep.x);
p.list?.push(3);
p.opts = undefined;
console.log(p.list?.join("-"), p.opts, new Person().list?.length);
class Cell {
    #value_accessor_storage;
    get value() { return this.#value_accessor_storage; }
    set value(value) { this.#value_accessor_storage = value; }
    constructor(value) { this.value = value; }
    map(f) { return new Cell(f(this.value)); }
}
const cell = new Cell(2).map((v) => `n${v}`);
cell.value += "!";
console.log(cell.value, new Cell([1]).value.length);
export {};
