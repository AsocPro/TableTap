import { Game } from "./game";
import { DbConnection } from "./module_bindings";
import {
    allGames, allRulesets, connect, createGame, defaultDatabaseName, enforcementName, FALLBACK_DATABASE_NAME,
    joinGame, leaveGame, onGames, onRulesets,
    rulesetLabel, subscribeGames, type GameRow,
} from "./net";

// The SpacetimeDB server defaults to the host the page was loaded from, so
// opening the client from another device (e.g. a phone on the same LAN) just
// works. A build can bake in a different default (VITE_DEFAULT_SERVER, set by
// `dagger -m ci call build-client --server-uri ...`, used for the cloud
// deploy). Precedence: ?server=<host[:port]>, then the baked default, then the
// same-host default. The field on the game selection screen overrides all.
const DEFAULT_SERVER_PORT = 3000;

function fallbackServerAddress(): string {
    return import.meta.env.VITE_DEFAULT_SERVER || `${window.location.hostname}:${DEFAULT_SERVER_PORT}`;
}

function defaultServerAddress(): string {
    const param = new URLSearchParams(window.location.search).get("server");
    if (param) return param;
    return fallbackServerAddress();
}

function normalizeServerUri(value: string): string {
    let uri = value.trim();
    if (!uri) {
        uri = fallbackServerAddress();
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
// The ruleset preselected in the Create form
const DEFAULT_RULESET_KEY = "none";
// Backoff for building a new connection when the SDK's own reconnect gave up while in a game
const RECOVER_MIN_DELAY_MS = 1000;
const RECOVER_MAX_DELAY_MS = 10000;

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

    // The database the module was published under. Only worth touching when it is not the
    // default, so it lives in a collapsed section (opened if ?db= is given).
    const databaseInput = document.createElement("input");
    databaseInput.type = "text";
    databaseInput.placeholder = `Database name (${FALLBACK_DATABASE_NAME})`;
    databaseInput.id = "database-input";
    databaseInput.value = defaultDatabaseName();
    databaseInput.setAttribute("aria-label", "Database name");
    const advanced = document.createElement("details");
    advanced.className = "advanced";
    advanced.open = new URLSearchParams(window.location.search).has("db");
    const advancedSummary = document.createElement("summary");
    advancedSummary.textContent = "Advanced";
    advanced.append(advancedSummary, databaseInput);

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
    // Filled from the `ruleset_info` rows
    const createRuleset = document.createElement("select");
    createRuleset.id = "new-game-ruleset";
    createRuleset.title = "Ruleset";
    const createButton = document.createElement("button");
    createButton.type = "submit";
    createButton.textContent = "Create game";
    createButton.id = "create-game-btn";
    createForm.append(createName, createDescription, createRuleset, createButton);

    screen.append(title, playerRow, serverInput, advanced, status, gamesTitle, gameList, createForm);
    app.appendChild(screen);

    let conn: DbConnection | null = null;
    let disconnect: (() => void) | null = null;
    let busy = false;
    // The game on screen and its id (null on the start screen)
    let game: Game | null = null;
    let gameId: bigint | null = null;
    // Set while a new connection is being built to get back into `gameId` after the old
    // one ended for good; counts the attempts for the backoff
    let recovering = 0;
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

    const setGameParam = (id: bigint | null) => {
        const url = new URL(window.location.href);
        if (id === null) url.searchParams.delete("game");
        else url.searchParams.set("game", id.toString());
        history.replaceState(null, "", url);
    };

    // Shows the board for `id`, replacing any game already on screen (after a recovery the
    // new connection gets a fresh Game, so its rows and subscriptions are all consistent)
    const enterGame = (activeConn: DbConnection, id: bigint) => {
        game?.dispose();
        recovering = 0;
        gameId = id;
        setGameParam(id);
        app.replaceChildren();
        game = new Game(app, activeConn, id, () => void leave());
        game.start();
    };

    // Leave game: leave_game, then back to the start screen on a fresh connection (same
    // identity through the saved token), so none of the game's row callbacks stay behind.
    const leave = async () => {
        const id = gameId;
        const activeConn = conn;
        game?.dispose();
        game = null;
        gameId = null;
        recovering = 0;
        setGameParam(null);
        app.replaceChildren(screen);
        if (id !== null && activeConn) {
            setStatus("Leaving…");
            try {
                await leaveGame(activeConn, id);
            } catch (err) {
                console.warn("leave_game failed:", err);
            }
        }
        start();
    };

    const run = async (action: (activeConn: DbConnection, name: string) => Promise<bigint>) => {
        if (busy || !conn) return;
        const name = playerName();
        if (name === null) return;
        const activeConn = conn;
        busy = true;
        setStatus("Joining…");
        try {
            const joined = await action(activeConn, name);
            enterGame(activeConn, joined);
        } catch (err) {
            setStatus(err instanceof Error ? err.message : String(err), true);
        } finally {
            busy = false;
        }
    };

    const join = (id: bigint) => run(async (c, name) => {
        await joinGame(c, id, name, playerColor());
        return id;
    });

    const renderRulesets = () => {
        if (!conn) return;
        const selected = createRuleset.value || DEFAULT_RULESET_KEY;
        createRuleset.replaceChildren(...allRulesets(conn).map((info) => {
            const option = new Option(info.label, info.key);
            option.title = info.description;
            return option;
        }));
        if ([...createRuleset.options].some((o) => o.value === selected)) createRuleset.value = selected;
    };

    const renderGames = () => {
        if (!conn) return;
        const c = conn;
        const games = allGames(c);
        gameList.replaceChildren(...games.map((game: GameRow) => {
            const item = document.createElement("li");
            item.className = "game-item";
            const text = document.createElement("div");
            text.className = "game-text";
            const name = document.createElement("strong");
            name.textContent = game.name;
            const description = document.createElement("span");
            description.textContent = game.description;
            const rules = document.createElement("span");
            rules.className = "game-rules";
            rules.textContent = `${rulesetLabel(c, game)} · Rules: ${enforcementName(game)}`;
            text.append(name, description, rules);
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

    // A new connection to the server in the address field. On the start screen this lists the
    // games; while recovering it joins `gameId` again and shows a fresh board.
    const start = () => {
        disconnect?.();
        conn = null;
        gameList.replaceChildren();
        const serverUri = normalizeServerUri(serverInput.value);
        const databaseName = databaseInput.value.trim() || defaultDatabaseName();
        if (!game) setStatus(`Connecting to ${serverUri} (database ${databaseName})…`);
        disconnect = connect(serverUri, databaseName, {
            onConnect: (c) => {
                conn = c;
                const refresh = () => {
                    renderRulesets();
                    renderGames();
                };
                onGames(c, { insert: renderGames, update: renderGames, delete: renderGames });
                onRulesets(c, { insert: refresh, update: refresh, delete: refresh });
                subscribeGames(c, () => {
                    setStatus("");
                    refresh();
                    if (recovering > 0 && gameId !== null) {
                        rejoin(c, gameId);
                        return;
                    }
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
                conn = null;
                if (recovering > 0) recover(message);
                else setStatus(message, true);
            },
            // The SDK keeps the connection, its subscriptions and callbacks, and diffs the
            // cache when it is back; only presence-independent state needs redoing.
            onReconnecting: (message) => {
                if (game) game.setConnectionStatus(message);
                else setStatus(message, true);
            },
            onReconnected: (c) => {
                if (game && gameId !== null) {
                    game.setConnectionStatus(null);
                    rejoin(c, gameId);
                } else {
                    setStatus("");
                }
            },
            onLost: (message) => {
                conn = null;
                if (game) recover(message);
                else setStatus(message, true);
            },
        });
    };

    // Call join_game again with the saved name and color after a reconnect: the player row
    // survives a dropped connection, but not a wiped database. A new connection (recovery)
    // also needs a new Game; the SDK's own reconnect keeps the current one.
    const rejoin = (c: DbConnection, id: bigint) => {
        const name = localStorage.getItem(NAME_KEY) ?? nameInput.value.trim();
        joinGame(c, id, name, playerColor()).then(() => {
            if (recovering > 0) enterGame(c, id);
        }).catch((err) => {
            const message = err instanceof Error ? err.message : String(err);
            console.warn("Rejoining failed:", message);
            // The game is gone (or we may no longer join): back to the games list
            game?.dispose();
            game = null;
            gameId = null;
            recovering = 0;
            setGameParam(null);
            app.replaceChildren(screen);
            setStatus(`Could not rejoin game ${id}: ${message}`, true);
        });
    };

    // The SDK gave up on the connection while a game is on screen: keep the (stale) board,
    // and build new connections with backoff until one gets back into the game.
    const recover = (message: string) => {
        recovering += 1;
        const delay = Math.min(RECOVER_MAX_DELAY_MS, RECOVER_MIN_DELAY_MS * 2 ** (recovering - 1));
        game?.setConnectionStatus(`Connection lost (${message}). Reconnecting in ${Math.ceil(delay / 1000)} s…`);
        setTimeout(() => {
            if (recovering > 0 && gameId !== null) start();
        }, delay);
    };

    createForm.addEventListener("submit", (e) => {
        e.preventDefault();
        const gameName = createName.value.trim();
        if (!gameName) {
            setStatus("Enter a name for the new game.", true);
            createName.focus();
            return;
        }
        const rulesetKey = createRuleset.value || DEFAULT_RULESET_KEY;
        run((c, name) => createGame(c, gameName, createDescription.value.trim(), name, playerColor(), rulesetKey));
    });
    for (const input of [serverInput, databaseInput]) {
        input.addEventListener("change", start);
        input.addEventListener("keypress", (e) => {
            if (e.key === "Enter") input.blur();
        });
    }

    start();
});
