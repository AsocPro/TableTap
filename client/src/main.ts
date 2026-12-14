import { Game } from "./game";

// The SpacetimeDB server defaults to the host the page was loaded from, so
// opening the client from another device (e.g. a phone on the same LAN) just
// works. It can be overridden with ?server=<host[:port]> or the field on the
// game selection screen.
const DEFAULT_SERVER_PORT = 3000;

function defaultServerAddress(): string {
    const param = new URLSearchParams(window.location.search).get("server");
    if (param) return param;
    return `${window.location.hostname}:${DEFAULT_SERVER_PORT}`;
}

function normalizeServerUri(value: string): string {
    let uri = value.trim();
    if (!uri) {
        uri = `${window.location.hostname}:${DEFAULT_SERVER_PORT}`;
    }
    if (/^https?:\/\//.test(uri)) {
        // http -> ws, https -> wss
        uri = uri.replace(/^http/, "ws");
    } else if (!/^wss?:\/\//.test(uri)) {
        uri = `ws://${uri}`;
    }
    return uri;
}

// iOS Safari ignores user-scalable=no; cancelling its proprietary gesture
// events blocks native page pinch-zoom. The board's own pinch zoom is driven
// by raw touch events, so it is unaffected.
for (const type of ["gesturestart", "gesturechange", "gestureend"]) {
    document.addEventListener(type, (e) => e.preventDefault());
}

// Keep desktop fixed too: ctrl+wheel (including trackpad pinch) outside the
// board would otherwise zoom the whole page. The board viewport has its own
// wheel handler that zooms the play area.
document.addEventListener("wheel", (e) => {
    if (e.ctrlKey) e.preventDefault();
}, { passive: false });

document.addEventListener("DOMContentLoaded", () => {
    const app = document.getElementById("app")!;

    const screen = document.createElement("div");
    screen.className = "game-select";

    const title = document.createElement("h1");
    title.textContent = "Tabletop War Game";

    const input = document.createElement("input");
    input.type = "text";
    input.placeholder = "Enter game ID (number)";
    input.id = "game-id-input";

    const serverInput = document.createElement("input");
    serverInput.type = "text";
    serverInput.placeholder = "Server address (host:port)";
    serverInput.id = "server-input";
    serverInput.value = defaultServerAddress();

    const button = document.createElement("button");
    button.textContent = "Start Game";
    button.id = "start-game-btn";

    screen.appendChild(title);
    screen.appendChild(input);
    screen.appendChild(serverInput);
    screen.appendChild(button);
    app.appendChild(screen);

    const startGame = () => {
        const value = input.value.trim();
        let gameId: bigint = 1n;
        if (value && !isNaN(Number(value))) {
            gameId = BigInt(value);
        }
        const serverUri = normalizeServerUri(serverInput.value);
        app.replaceChildren();
        const game = new Game(app, gameId, serverUri);
        game.start();
    };

    button.addEventListener("click", startGame);
    const startOnEnter = (e: KeyboardEvent) => {
        if (e.key === "Enter") startGame();
    };
    input.addEventListener("keypress", startOnEnter);
    serverInput.addEventListener("keypress", startOnEnter);

    // Allow joining a game directly via ?game=<id>
    const gameParam = new URLSearchParams(window.location.search).get("game");
    if (gameParam && !isNaN(Number(gameParam))) {
        input.value = gameParam;
        startGame();
    }
});
