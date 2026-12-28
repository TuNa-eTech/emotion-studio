// This function and its arguments are entirely inside the fresh JS context.
// Nothing in the context can call back into the editor.
(function (body, project) {
    const stringify = JSON.stringify;
    const slice = Function.call.bind(String.prototype.slice);
    const text = String;
    const PromiseType = Promise;
    let log = "";
    function write(...args) {
        for (let i = 0; i < args.length && log.length < 4096; i++) {
            const value = args[i];
            const part = typeof value === "object" ? stringify(value) : text(value);
            log += (i ? " " : "") + slice(part, 0, 4096 - log.length);
        }
        if (log.length < 4096) log += "\n";
    }
    try {
        const value = body(project, {log: write});
        if (value instanceof PromiseType) throw new Error("Return a synchronous value. Imports are unavailable.");
        return stringify({value: value === undefined ? "undefined" : value, log});
    } catch (error) {
        const message = slice(error?.message ?? text(error), 0, 1024);
        const stack = slice(error?.stack ?? "", 0, 1024);
        return stringify({value: null, log, error: {message, stack}});
    }
})
