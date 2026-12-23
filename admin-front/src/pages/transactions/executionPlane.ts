/** Derive the provider badge execution plane from the route meta. */
export const transactionExecutionPlane = (sandboxMirror: unknown): "LIVE" | "SANDBOX" =>
    sandboxMirror === true ? "SANDBOX" : "LIVE";
