/// <reference types="vite/client" />

interface ImportMetaEnv {
    /** Default SpacetimeDB address baked in at build time (optional). */
    readonly VITE_DEFAULT_SERVER?: string;
}
