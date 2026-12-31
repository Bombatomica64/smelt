"use strict";
var __runInitializers = (this && this.__runInitializers) || function (thisArg, initializers, value) {
    var useValue = arguments.length > 2;
    for (var i = 0; i < initializers.length; i++) {
        value = useValue ? initializers[i].call(thisArg, value) : initializers[i].call(thisArg);
    }
    return useValue ? value : void 0;
};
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
const log = [];
function sealed(value, context) { log.push("sealed " + context.name); }
function louder(value, _context) {
    return function () { return "replaced " + value.call(this); };
}
function trimmed(value, _context) {
    return function (text) { value.call(this, text.trim()); };
}
function arrow(value, _context) {
    return (by) => by * 100;
}
function doubled(value, _context) {
    return { get() { return value.get.call(this) * 2; }, init: (first) => first + 1 };
}
function twice(value, _context) {
    return function (name) { return value.call(this, name) + value.call(this, name); };
}
function captured(value, context) {
    context.addInitializer(function () { log.push("captured " + value.call(this)); });
}
function shown(_value, context) {
    return (first) => String(context.name) + "=" + first;
}
let Example = (() => {
    let _classDecorators = [sealed];
    let _classDescriptor;
    let _classExtraInitializers = [];
    let _classThis;
    let _staticExtraInitializers = [];
    let _instanceExtraInitializers = [];
    let _static_make_decorators;
    let _name_decorators;
    let _name_initializers = [];
    let _name_extraInitializers = [];
    let _size_decorators;
    let _size_initializers = [];
    let _size_extraInitializers = [];
    let _get_title_decorators;
    let _set_label_decorators;
    let _grow_decorators;
    let _own_decorators;
    var Example = class {
        static { _classThis = this; }
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _name_decorators = [shown];
            _size_decorators = [doubled];
            _get_title_decorators = [louder];
            _set_label_decorators = [trimmed];
            _grow_decorators = [arrow];
            _static_make_decorators = [twice];
            _own_decorators = [captured];
            __esDecorate(this, null, _static_make_decorators, { kind: "method", name: "make", static: true, private: false, access: { has: obj => "make" in obj, get: obj => obj.make }, metadata: _metadata }, null, _staticExtraInitializers);
            __esDecorate(this, null, _size_decorators, { kind: "accessor", name: "size", static: false, private: false, access: { has: obj => "size" in obj, get: obj => obj.size, set: (obj, value) => { obj.size = value; } }, metadata: _metadata }, _size_initializers, _size_extraInitializers);
            __esDecorate(this, null, _get_title_decorators, { kind: "getter", name: "title", static: false, private: false, access: { has: obj => "title" in obj, get: obj => obj.title }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _set_label_decorators, { kind: "setter", name: "label", static: false, private: false, access: { has: obj => "label" in obj, set: (obj, value) => { obj.label = value; } }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _grow_decorators, { kind: "method", name: "grow", static: false, private: false, access: { has: obj => "grow" in obj, get: obj => obj.grow }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _own_decorators, { kind: "method", name: "own", static: false, private: false, access: { has: obj => "own" in obj, get: obj => obj.own }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(null, null, _name_decorators, { kind: "field", name: "name", static: false, private: false, access: { has: obj => "name" in obj, get: obj => obj.name, set: (obj, value) => { obj.name = value; } }, metadata: _metadata }, _name_initializers, _name_extraInitializers);
            __esDecorate(null, _classDescriptor = { value: _classThis }, _classDecorators, { kind: "class", name: _classThis.name, metadata: _metadata }, null, _classExtraInitializers);
            Example = _classThis = _classDescriptor.value;
            if (_metadata) Object.defineProperty(_classThis, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            __runInitializers(_classThis, _staticExtraInitializers);
            __runInitializers(_classThis, _classExtraInitializers);
        }
        name = (__runInitializers(this, _instanceExtraInitializers), __runInitializers(this, _name_initializers, "one"));
        #size_accessor_storage = (__runInitializers(this, _name_extraInitializers), __runInitializers(this, _size_initializers, 3));
        get size() { return this.#size_accessor_storage; }
        set size(value) { this.#size_accessor_storage = value; }
        get title() { return "title of " + this.name; }
        set label(text) { this.name = text; }
        grow(by) { return by + this.size; }
        static make(name) { return "made " + name; }
        word = (__runInitializers(this, _size_extraInitializers), "w");
        own() { return "own " + (this instanceof Example); }
        static plain(name) { return "plain " + name; }
    };
    return Example = _classThis;
})();
const example = new Example();
console.log(log.join());
console.log(example.name, example.size, example.title, example.grow(2), example.own());
example.label = "  two ";
example.size = 7;
console.log(example.name, example.size, Example.make("a"), Example.plain("b"));
