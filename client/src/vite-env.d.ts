/// <reference types="vite/client" />

interface ImportMetaEnv {
    /** Default SpacetimeDB address baked in at build time (optional). */
    readonly VITE_DEFAULT_SERVER?: string;
    /** SpacetimeDB database name baked in at build time (optional, defaults to `tabletap`). */
    readonly VITE_DATABASE_NAME?: string;
}
