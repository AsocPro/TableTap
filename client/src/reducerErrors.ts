// SpacetimeDB 2.x reducer calls return a Promise that rejects when the reducer
// fails. The client calls reducers fire-and-forget (as it did with the 1.x
// SDK), so log failures instead of leaving unhandled promise rejections.
export function logReducerError(err: unknown): void {
    console.warn('Reducer call failed:', err);
}
