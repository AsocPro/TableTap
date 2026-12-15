import { DbConnection } from '../module_bindings';
import {
    cancelOverride, onOverrideRequests, onPlayers, overrideStatus, ownIdentity, requestOverride,
    resolveOverride, type OverrideRequestRow, type PlayerRow,
} from '../net';

const NOTE_MAX_LENGTH = 200;

// Banners above the board built from this game's `override_request` rows
// (docs/STEP3_ENGINE_CONTRACT.md, Client):
// - your own Draft: "Not allowed: {summary}: {reason}" with a note field, [Request override]
//   and [Dismiss] (cancel_override)
// - your own Pending request: "Waiting for approval: {summary}" with [Cancel]
// - another player's Pending request: "{name} asks: {summary} ({reason}) {note}" with
//   [Approve] and [Reject]
// The server decides what is allowed and who may resolve; this only shows rows and forwards
// button presses. All text is set with textContent.
export class OverrideBanner {
    readonly element: HTMLDivElement;
    private requests = new Map<bigint, OverrideRequestRow>();
    // Player rows of this game by identity (hex)
    private players = new Map<string, PlayerRow>();
    // Typed notes survive re-renders, keyed by request id
    private notes = new Map<bigint, string>();
    private errors = new Map<bigint, string>();
    private frameRequested = false;

    constructor(private dbConnection: DbConnection, private gameId: bigint) {
        this.element = document.createElement('div');
        this.element.className = 'override-banners';
        this.element.id = 'override-banners';

        onOverrideRequests(dbConnection, {
            insert: (row) => this.upsert(row),
            update: (_old, row) => this.upsert(row),
            delete: (row) => {
                if (this.requests.delete(row.id)) this.scheduleRender();
            },
        });
        onPlayers(dbConnection, {
            insert: (row) => this.upsertPlayer(row),
            update: (_old, row) => this.upsertPlayer(row),
            delete: (row) => {
                const key = row.identity.toHexString();
                if (this.players.get(key)?.id === row.id) this.players.delete(key);
                this.scheduleRender();
            },
        });
    }

    private upsert(row: OverrideRequestRow) {
        if (row.gameId !== this.gameId) return;
        this.requests.set(row.id, row);
        this.scheduleRender();
    }

    private upsertPlayer(row: PlayerRow) {
        if (row.gameId !== this.gameId) return;
        this.players.set(row.identity.toHexString(), row);
        this.scheduleRender();
    }

    // Several rows usually change in one transaction; render once afterwards. Rendering
    // rebuilds the banners, so a note field that has focus is left alone until it loses it.
    private scheduleRender() {
        if (this.frameRequested) return;
        this.frameRequested = true;
        requestAnimationFrame(() => {
            this.frameRequested = false;
            this.render();
        });
    }

    private render() {
        const active = document.activeElement;
        if (active instanceof HTMLInputElement && this.element.contains(active)) {
            active.addEventListener('blur', () => this.scheduleRender(), { once: true });
            return;
        }
        const me = ownIdentity(this.dbConnection);
        const rows = [...this.requests.values()].sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
        const banners: HTMLElement[] = [];
        for (const row of rows) {
            const status = overrideStatus(row);
            const mine = !!me && row.requester.isEqual(me);
            if (mine && status === 'Draft') banners.push(this.draftBanner(row));
            else if (mine && status === 'Pending') banners.push(this.waitingBanner(row));
            else if (!mine && status === 'Pending') banners.push(this.askBanner(row));
        }
        // Forget notes and errors of requests that no longer show
        const shown = new Set(banners.map((b) => b.dataset.requestId));
        for (const map of [this.notes, this.errors]) {
            for (const id of map.keys()) if (!shown.has(id.toString())) map.delete(id);
        }
        this.element.replaceChildren(...banners);
    }

    private banner(row: OverrideRequestRow, kind: string, text: string): HTMLDivElement {
        const banner = document.createElement('div');
        banner.className = `override-banner ${kind}`;
        banner.dataset.requestId = row.id.toString();
        const message = document.createElement('span');
        message.className = 'override-text';
        message.textContent = text;
        banner.appendChild(message);
        return banner;
    }

    private button(label: string, className: string, action: () => Promise<void>, row: OverrideRequestRow) {
        const button = document.createElement('button');
        button.type = 'button';
        button.className = className;
        button.textContent = label;
        button.addEventListener('click', () => {
            button.disabled = true;
            this.errors.delete(row.id);
            action().catch((err) => {
                this.errors.set(row.id, err instanceof Error ? err.message : String(err));
                this.scheduleRender();
            }).finally(() => {
                button.disabled = false;
            });
        });
        return button;
    }

    private addError(banner: HTMLElement, row: OverrideRequestRow) {
        const error = this.errors.get(row.id);
        if (error === undefined) return;
        const line = document.createElement('div');
        line.className = 'override-error';
        line.textContent = error;
        banner.appendChild(line);
    }

    private draftBanner(row: OverrideRequestRow): HTMLDivElement {
        const banner = this.banner(row, 'draft', `Not allowed: ${row.summary}: ${row.reason}`);
        const note = document.createElement('input');
        note.type = 'text';
        note.className = 'override-note';
        note.placeholder = 'Note (optional)';
        note.maxLength = NOTE_MAX_LENGTH;
        note.value = this.notes.get(row.id) ?? '';
        note.addEventListener('input', () => this.notes.set(row.id, note.value));
        const request = () => requestOverride(this.dbConnection, this.gameId, row.id, note.value.trim());
        note.addEventListener('keydown', (e) => {
            if (e.key === 'Enter') requestButton.click();
        });
        const requestButton = this.button('Request override', 'override-request', request, row);
        const dismiss = this.button('Dismiss', 'override-dismiss',
            () => cancelOverride(this.dbConnection, this.gameId, row.id), row);
        const controls = document.createElement('div');
        controls.className = 'override-controls';
        controls.append(note, requestButton, dismiss);
        banner.appendChild(controls);
        this.addError(banner, row);
        return banner;
    }

    private waitingBanner(row: OverrideRequestRow): HTMLDivElement {
        const banner = this.banner(row, 'waiting', `Waiting for approval: ${row.summary}`);
        const controls = document.createElement('div');
        controls.className = 'override-controls';
        controls.appendChild(this.button('Cancel', 'override-cancel',
            () => cancelOverride(this.dbConnection, this.gameId, row.id), row));
        banner.appendChild(controls);
        this.addError(banner, row);
        return banner;
    }

    private askBanner(row: OverrideRequestRow): HTMLDivElement {
        const name = this.players.get(row.requester.toHexString())?.name ?? 'A former player';
        const text = `${name} asks: ${row.summary} (${row.reason})${row.note ? ` ${row.note}` : ''}`;
        const banner = this.banner(row, 'ask', text);
        const controls = document.createElement('div');
        controls.className = 'override-controls';
        controls.append(
            this.button('Approve', 'override-approve',
                () => resolveOverride(this.dbConnection, this.gameId, row.id, true), row),
            this.button('Reject', 'override-reject',
                () => resolveOverride(this.dbConnection, this.gameId, row.id, false), row),
        );
        banner.appendChild(controls);
        this.addError(banner, row);
        return banner;
    }
}
