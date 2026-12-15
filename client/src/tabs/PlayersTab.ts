import { DbConnection } from '../module_bindings';
import type { Identity } from 'spacetimedb';
import {
    ENFORCEMENT_MODES, enforcementName, isOwner, onPlayers, onRulesets, ownIdentity, rulesetLabel,
    setEnforcement, type EnforcementName, type GameRow, type PlayerRow,
} from '../net';

// Header "Ruleset: {label} · Rules: {mode}" (the owner gets a select that calls
// set_enforcement), a Leave game button, and the game's `player` rows: color swatch, name,
// online dot and an owner badge. Everything shown comes straight from subscribed rows; text
// is set with textContent.
export class PlayersTab {
    private list: HTMLUListElement;
    private players = new Map<bigint, PlayerRow>();
    private owner: Identity | undefined;
    private game: GameRow | undefined;
    private rulesetText: HTMLSpanElement;
    private modeText: HTMLSpanElement;
    private modeSelect: HTMLSelectElement;
    private modeError: HTMLDivElement;

    constructor(container: HTMLDivElement, private dbConnection: DbConnection, private gameId: bigint,
                onLeave: () => void) {
        const rules = document.createElement('div');
        rules.className = 'rules-header';
        rules.id = 'rules-header';
        this.rulesetText = document.createElement('span');
        this.rulesetText.id = 'ruleset-label';
        const separator = document.createElement('span');
        separator.textContent = ' · Rules: ';
        this.modeText = document.createElement('span');
        this.modeText.id = 'enforcement-label';
        this.modeSelect = document.createElement('select');
        this.modeSelect.id = 'enforcement-select';
        this.modeSelect.append(...ENFORCEMENT_MODES.map((mode) => new Option(mode, mode)));
        this.modeSelect.hidden = true;
        this.modeSelect.addEventListener('change', () => this.changeMode(this.modeSelect.value as EnforcementName));
        rules.append(this.rulesetText, separator, this.modeText, this.modeSelect);

        this.modeError = document.createElement('div');
        this.modeError.className = 'rules-error';
        this.modeError.hidden = true;

        const leave = document.createElement('button');
        leave.type = 'button';
        leave.id = 'leave-game-btn';
        leave.className = 'leave-game';
        leave.textContent = 'Leave game';
        leave.title = 'Leave this game and go back to the games list';
        leave.addEventListener('click', onLeave);

        const title = document.createElement('h3');
        title.textContent = 'Players';
        title.style.margin = '10px 0';

        this.list = document.createElement('ul');
        this.list.className = 'player-list';

        container.append(rules, this.modeError, leave, title, this.list);

        onRulesets(dbConnection, {
            insert: () => this.renderRules(),
            update: () => this.renderRules(),
            delete: () => this.renderRules(),
        });

        onPlayers(dbConnection, {
            insert: (row) => this.upsert(row),
            update: (_old, row) => this.upsert(row),
            delete: (row) => {
                if (this.players.delete(row.id)) this.render();
            },
        });
    }

    // The game's `games` row changed (owner, ruleset, enforcement)
    setGame(game: GameRow) {
        this.game = game;
        this.owner = game.owner;
        this.renderRules();
        this.render();
    }

    private renderRules() {
        const game = this.game;
        if (!game) return;
        this.rulesetText.textContent = `Ruleset: ${rulesetLabel(this.dbConnection, game)}`;
        const mode = enforcementName(game);
        const owner = isOwner(this.dbConnection, game);
        this.modeText.textContent = mode;
        this.modeText.hidden = owner;
        this.modeSelect.hidden = !owner;
        this.modeSelect.value = mode;
    }

    private changeMode(mode: EnforcementName) {
        this.modeError.hidden = true;
        setEnforcement(this.dbConnection, this.gameId, mode).catch((err) => {
            this.modeError.textContent = err instanceof Error ? err.message : String(err);
            this.modeError.hidden = false;
            // Show the server's value again
            this.renderRules();
        });
    }

    private upsert(row: PlayerRow) {
        if (row.gameId !== this.gameId) return;
        this.players.set(row.id, row);
        this.render();
    }

    private render() {
        const me = ownIdentity(this.dbConnection);
        const rows = [...this.players.values()].sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
        const items = rows.map((player) => {
            const item = document.createElement('li');
            item.className = 'player';
            item.classList.toggle('offline', !player.online);

            const swatch = document.createElement('span');
            swatch.className = 'player-swatch';
            swatch.style.backgroundColor = player.color;

            const name = document.createElement('span');
            name.className = 'player-name';
            name.textContent = player.name;

            item.append(swatch, name);

            if (me && player.identity.isEqual(me)) {
                const you = document.createElement('span');
                you.className = 'player-you';
                you.textContent = '(you)';
                item.appendChild(you);
            }
            if (this.owner && player.identity.isEqual(this.owner)) {
                const badge = document.createElement('span');
                badge.className = 'player-badge';
                badge.textContent = 'owner';
                item.appendChild(badge);
            }

            const dot = document.createElement('span');
            dot.className = 'player-online';
            dot.title = player.online ? 'Online' : 'Offline';
            dot.setAttribute('aria-label', dot.title);
            item.appendChild(dot);
            return item;
        });
        this.list.replaceChildren(...items);
    }
}
