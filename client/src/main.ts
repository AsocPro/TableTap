import { Game } from "./game";
import { DbConnection } from "./module_bindings";
import { allGames, connect, createGame, joinGame, onGames, subscribeGames, type GameRow } from "./net";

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

// The player name and color are remembered between visits. The color is only sent once the
// player has picked one; until then the server chooses from its palette.
const NAME_KEY = "tabletap.playerName";
const COLOR_KEY = "tabletap.playerColor";
const DEFAULT_PICKER_COLOR = "#3498db";

function label(text: string, control: HTMLElement): HTMLLabelElement {
    const element = document.createElement("label");
    const caption = document.createElement("span");
    caption.textContent = text;
    element.append(caption, control);
    return element;
}

document.addEventListener("DOMContentLoaded", () => {
    const app = document.getElementById("app")!;
    const params = new URLSearchParams(window.location.search);

    const screen = document.createElement("div");
    screen.className = "game-select";

    const title = document.createElement("h1");
    title.textContent = "Tabletop War Game";

    // ----- Who you are -----
    const nameInput = document.createElement("input");
    nameInput.type = "text";
    nameInput.placeholder = "Your name";
    nameInput.id = "player-name-input";
    nameInput.maxLength = 32;
    nameInput.value = localStorage.getItem(NAME_KEY) ?? "";

    const colorInput = document.createElement("input");
    colorInput.type = "color";
    colorInput.id = "player-color-input";
    colorInput.value = localStorage.getItem(COLOR_KEY) ?? DEFAULT_PICKER_COLOR;
    colorInput.title = "Your color";
    colorInput.addEventListener("input", () => localStorage.setItem(COLOR_KEY, colorInput.value));

    const playerRow = document.createElement("div");
    playerRow.className = "player-row";
    playerRow.append(nameInput, colorInput);

    const serverInput = document.createElement("input");
    serverInput.type = "text";
    serverInput.placeholder = "Server address (host:port)";
    serverInput.id = "server-input";
    serverInput.value = defaultServerAddress();

    const status = document.createElement("p");
    status.className = "status";
    status.id = "start-status";

    // ----- Games -----
    const gamesTitle = document.createElement("h2");
    gamesTitle.textContent = "Games";
    const gameList = document.createElement("ul");
    gameList.className = "game-list";
    gameList.id = "game-list";

    // ----- Create -----
    const createForm = document.createElement("form");
    createForm.className = "create-game";
    createForm.id = "create-game-form";
    const createName = document.createElement("input");
    createName.type = "text";
    createName.placeholder = "New game name";
    createName.id = "new-game-name";
    createName.maxLength = 64;
    const createDescription = document.createElement("input");
    createDescription.type = "text";
    createDescription.placeholder = "Description (optional)";
    createDescription.id = "new-game-description";
    const createButton = document.createElement("button");
    createButton.type = "submit";
    createButton.textContent = "Create game";
    createButton.id = "create-game-btn";
    createForm.append(createName, createDescription, createButton);

    screen.append(title, playerRow, serverInput, status, gamesTitle, gameList, createForm);
    app.appendChild(screen);

    let conn: DbConnection | null = null;
    let disconnect: (() => void) | null = null;
    let busy = false;
    let inGame = false;
    // ?game=N joins that game as soon as the games list is in (needs a saved name)
    let autoJoin: bigint | null = null;
    const gameParam = params.get("game");
    if (gameParam && /^\d+$/.test(gameParam)) autoJoin = BigInt(gameParam);

    const setStatus = (text: string, isError = false) => {
        status.textContent = text;
        status.classList.toggle("error", isError);
    };

    const playerName = (): string | null => {
        const name = nameInput.value.trim();
        if (!name) {
            setStatus("Enter your name first.", true);
            nameInput.focus();
            return null;
        }
        localStorage.setItem(NAME_KEY, name);
        return name;
    };
    const playerColor = () => localStorage.getItem(COLOR_KEY) ?? "";

    const enterGame = (activeConn: DbConnection, gameId: bigint) => {
        inGame = true;
        const url = new URL(window.location.href);
        url.searchParams.set("game", gameId.toString());
        history.replaceState(null, "", url);
        app.replaceChildren();
        const game = new Game(app, activeConn, gameId);
        game.start();
    };

    const run = async (action: (activeConn: DbConnection, name: string) => Promise<bigint>) => {
        if (busy || !conn) return;
        const name = playerName();
        if (name === null) return;
        const activeConn = conn;
        busy = true;
        setStatus("Joining…");
        try {
            const gameId = await action(activeConn, name);
            enterGame(activeConn, gameId);
        } catch (err) {
            setStatus(err instanceof Error ? err.message : String(err), true);
        } finally {
            busy = false;
        }
    };

    const join = (gameId: bigint) => run(async (c, name) => {
        await joinGame(c, gameId, name, playerColor());
        return gameId;
    });

    const renderGames = () => {
        if (!conn) return;
        const games = allGames(conn).sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
        gameList.replaceChildren(...games.map((game: GameRow) => {
            const item = document.createElement("li");
            item.className = "game-item";
            const text = document.createElement("div");
            text.className = "game-text";
            const name = document.createElement("strong");
            name.textContent = game.name;
            const description = document.createElement("span");
            description.textContent = game.description;
            text.append(name, description);
            const button = document.createElement("button");
            button.type = "button";
            button.textContent = "Join";
            button.dataset.gameId = game.id.toString();
            button.addEventListener("click", () => join(game.id));
            item.append(text, button);
            return item;
        }));
        if (games.length === 0) {
            const empty = document.createElement("li");
            empty.className = "game-empty";
            empty.textContent = "No games yet. Create one below.";
            gameList.appendChild(empty);
        }
    };

    const start = () => {
        disconnect?.();
        conn = null;
        gameList.replaceChildren();
        const serverUri = normalizeServerUri(serverInput.value);
        setStatus(`Connecting to ${serverUri}…`);
        disconnect = connect(serverUri, {
            onConnect: (c) => {
                conn = c;
                onGames(c, { insert: renderGames, update: renderGames, delete: renderGames });
                subscribeGames(c, () => {
                    setStatus("");
                    renderGames();
                    if (autoJoin !== null) {
                        const target = autoJoin;
                        autoJoin = null;
                        if (nameInput.value.trim()) {
                            join(target);
                        } else {
                            setStatus(`Enter your name, then join game ${target}.`);
                            nameInput.focus();
                        }
                    }
                });
            },
            onError: (message) => {
                if (inGame) {
                    console.warn(message);
                } else {
                    conn = null;
                    setStatus(message, true);
                }
            },
        });
    };

    createForm.addEventListener("submit", (e) => {
        e.preventDefault();
        const gameName = createName.value.trim();
        if (!gameName) {
            setStatus("Enter a name for the new game.", true);
            createName.focus();
            return;
        }
        run((c, name) => createGame(c, gameName, createDescription.value.trim(), name, playerColor()));
    });
    serverInput.addEventListener("change", start);
    serverInput.addEventListener("keypress", (e) => {
        if (e.key === "Enter") serverInput.blur();
    });

    start();
});
