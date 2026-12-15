import { DbConnection } from '../module_bindings';
import { logKind, onLogEntries, type LogEntryRow } from '../net';
import { insertById } from './insertById';

const ENTRY_BACKGROUND = 'white';
const HOVER_BACKGROUND = '#f0f0f0';
const SELECTED_BACKGROUND = '#e8f5e9';

interface Shown {
    element: HTMLDivElement;
    snapshotId: bigint | null;
}

// The game log: every `log_entry` row of this game, oldest first (the server keeps the newest
// 500, so pruned rows disappear here too). An entry is clickable while its `snapshot_id`
// names an existing snapshot; `onSelect` gets the snapshot id (null = back to the live
// board).
export class ActionLog {
    private logViewer!: HTMLDivElement;
    private logEntries!: HTMLDivElement;
    private selectedEntry: HTMLDivElement | null = null;
    private entries = new Map<bigint, Shown>();
    // Log entries by the snapshot they show
    private entriesBySnapshot = new Map<bigint, Set<HTMLDivElement>>();
    private clickable = new WeakSet<HTMLDivElement>();

    constructor(
        container: HTMLElement,
        dbConnection: DbConnection,
        private gameId: bigint,
        private onSelect: (snapshotId: bigint | null) => void,
        private hasSnapshot: (snapshotId: bigint) => boolean,
    ) {
        this.createLogViewer(container);
        onLogEntries(dbConnection, {
            insert: (row) => this.upsert(row),
            update: (_old, row) => this.upsert(row),
            delete: (row) => this.remove(row.id),
        });
    }

    private createLogViewer(container: HTMLElement) {
        this.logViewer = document.createElement('div');
        this.logViewer.className = 'action-log';
        this.logViewer.style.cssText = `
            height: 100%;
            box-sizing: border-box;
            overflow-y: auto;
            padding: 10px;
            background: #f5f5f5;
            border-radius: 4px;
        `;

        const title = document.createElement('h3');
        title.textContent = 'Action Log';
        title.style.margin = '0 0 10px 0';

        this.logEntries = document.createElement('div');
        this.logEntries.className = 'log-entries';

        const resetButton = document.createElement('button');
        resetButton.type = 'button';
        resetButton.id = 'reset-view-btn';
        resetButton.textContent = 'Reset View';
        resetButton.style.cssText = `
            margin-top: 10px;
            padding: 5px 10px;
            background: #4CAF50;
            color: white;
            border: none;
            border-radius: 4px;
            cursor: pointer;
        `;
        resetButton.addEventListener('click', () => this.resetView());

        this.logViewer.append(title, this.logEntries, resetButton);
        container.appendChild(this.logViewer);
    }

    // The text of an entry as shown in the log
    private describe(row: LogEntryRow): string {
        return `${row.at.toDate().toLocaleString()} - ${row.text}`;
    }

    private upsert(row: LogEntryRow) {
        if (row.gameId !== this.gameId) return;
        const existing = this.entries.get(row.id);
        if (existing) {
            // Rows are append-only on the server; a changed row just gets its text redrawn
            existing.element.firstElementChild!.textContent = this.describe(row);
            return;
        }
        const logEntry = document.createElement('div');
        logEntry.className = 'log-entry';
        logEntry.dataset.kind = logKind(row);
        logEntry.style.cssText = `
            padding: 8px;
            margin-bottom: 5px;
            background: ${ENTRY_BACKGROUND};
            border-radius: 4px;
            box-shadow: 0 1px 3px rgba(0,0,0,0.1);
        `;
        const content = document.createElement('div');
        content.textContent = this.describe(row);
        content.style.whiteSpace = 'pre-wrap';
        content.style.overflowWrap = 'anywhere';
        logEntry.appendChild(content);

        const snapshotId = row.snapshotId ?? null;
        if (snapshotId !== null) {
            logEntry.addEventListener('click', () => {
                if (this.clickable.has(logEntry)) this.activateSnapshot(logEntry, snapshotId);
            });
            logEntry.addEventListener('mouseover', () => {
                if (this.clickable.has(logEntry) && logEntry !== this.selectedEntry) logEntry.style.background = HOVER_BACKGROUND;
            });
            logEntry.addEventListener('mouseout', () => {
                if (logEntry !== this.selectedEntry) logEntry.style.background = ENTRY_BACKGROUND;
            });
            let set = this.entriesBySnapshot.get(snapshotId);
            if (!set) this.entriesBySnapshot.set(snapshotId, set = new Set());
            set.add(logEntry);
        }
        this.setClickable(logEntry, snapshotId !== null && this.hasSnapshot(snapshotId));
        this.entries.set(row.id, { element: logEntry, snapshotId });

        const atBottom = this.logViewer.scrollHeight - this.logViewer.scrollTop - this.logViewer.clientHeight < 20;
        insertById(this.logEntries, logEntry, row.id);
        if (atBottom) this.logViewer.scrollTop = this.logViewer.scrollHeight;
    }

    private remove(id: bigint) {
        const shown = this.entries.get(id);
        if (!shown) return;
        this.entries.delete(id);
        shown.element.remove();
        if (shown.snapshotId !== null) {
            const set = this.entriesBySnapshot.get(shown.snapshotId);
            set?.delete(shown.element);
            if (set && set.size === 0) this.entriesBySnapshot.delete(shown.snapshotId);
        }
        if (shown.element === this.selectedEntry) this.resetView();
    }

    // A snapshot appeared or was pruned: its entries become clickable or not. If it was
    // being shown, the board goes back to live.
    snapshotChanged(snapshotId: bigint, exists: boolean) {
        for (const entry of this.entriesBySnapshot.get(snapshotId) ?? []) {
            this.setClickable(entry, exists);
            if (!exists && entry === this.selectedEntry) this.resetView();
        }
    }

    private setClickable(logEntry: HTMLDivElement, clickable: boolean) {
        if (clickable) this.clickable.add(logEntry);
        else this.clickable.delete(logEntry);
        logEntry.style.cursor = clickable ? 'pointer' : '';
        logEntry.style.borderLeft = clickable ? '3px solid #4CAF50' : '3px solid #ccc';
        logEntry.dataset.snapshot = clickable ? 'yes' : 'no';
    }

    private activateSnapshot(logEntry: HTMLDivElement, snapshotId: bigint) {
        this.clearSelection();
        this.selectedEntry = logEntry;
        logEntry.style.background = SELECTED_BACKGROUND;
        this.onSelect(snapshotId);
    }

    private clearSelection() {
        if (this.selectedEntry) {
            this.selectedEntry.style.background = ENTRY_BACKGROUND;
            this.selectedEntry = null;
        }
    }

    private resetView() {
        this.clearSelection();
        this.onSelect(null);
    }
}
