import { DbConnection } from '../module_bindings';
import type { Identity } from 'spacetimedb';
import { onPlayers, ownIdentity, type PlayerRow } from '../net';

// Lists the game's `player` rows: color swatch, name, online dot and an owner badge.
// Everything shown comes straight from subscribed rows; text is set with textContent.
export class PlayersTab {
    private list: HTMLUListElement;
    private players = new Map<bigint, PlayerRow>();
    private owner: Identity | undefined;

    constructor(container: HTMLDivElement, private dbConnection: DbConnection, private gameId: bigint) {
        const title = document.createElement('h3');
        title.textContent = 'Players';
        title.style.margin = '0 0 10px';

        this.list = document.createElement('ul');
        this.list.className = 'player-list';

        container.appendChild(title);
        container.appendChild(this.list);

        onPlayers(dbConnection, {
            insert: (row) => this.upsert(row),
            update: (_old, row) => this.upsert(row),
            delete: (row) => {
                if (this.players.delete(row.id)) this.render();
            },
        });
    }

    setOwner(owner: Identity | undefined) {
        this.owner = owner;
        this.render();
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
