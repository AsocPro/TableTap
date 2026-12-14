import { DbConnection } from '../module_bindings';
import type { Action } from '../module_bindings/types';
import { insertById } from './insertById';

const ENTRY_BACKGROUND = 'white';
const HOVER_BACKGROUND = '#f0f0f0';
const SELECTED_BACKGROUND = '#e8f5e9';

// Entries whose action has a snapshot (`snapshot_id != 0`) are clickable while that snapshot
// exists; `onSelect` gets the snapshot id (null = back to the live board).
export class ActionLog {
    private logViewer!: HTMLDivElement;
    private logEntries!: HTMLDivElement;
    private selectedEntry: HTMLDivElement | null = null;
    private onSelect: (snapshotId: bigint | null) => void;
    // Log entries by the snapshot they show
    private entriesBySnapshot = new Map<bigint, HTMLDivElement[]>();
    private clickable = new WeakSet<HTMLDivElement>();

    constructor(
        container: HTMLElement,
        dbConnection: DbConnection,
        onSelect: (snapshotId: bigint | null) => void,
        private hasSnapshot: (snapshotId: bigint) => boolean,
    ) {
        this.onSelect = onSelect;
        this.createLogViewer(container);
        this.setupActionListeners(dbConnection);
    }

    private createLogViewer(container: HTMLElement) {
        // Create log viewer container
        this.logViewer = document.createElement('div');
        this.logViewer.style.cssText = `
            height: 100%;
            box-sizing: border-box;
            overflow-y: auto;
            padding: 10px;
            background: #f5f5f5;
            border-radius: 4px;
        `;

        // Create title
        const title = document.createElement('h3');
        title.textContent = 'Action Log';
        title.style.margin = '0 0 10px 0';

        // Create log entries container
        this.logEntries = document.createElement('div');

        // Create reset button
        const resetButton = document.createElement('button');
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

        // Assemble the log viewer
        this.logViewer.appendChild(title);
        this.logViewer.appendChild(this.logEntries);
        this.logViewer.appendChild(resetButton);
        container.appendChild(this.logViewer);
    }

    private setupActionListeners(dbConnection: DbConnection) {
        // Check if action table exists
        if (!dbConnection.db.action) {
            console.error('Action table not found');
            return;
        }

        // Listen for new action entries
        dbConnection.db.action.onInsert((_ctx, action) => {
            this.addLogEntry(action);
        });
    }

    private addLogEntry(action: Action) {
        const logEntries = this.logEntries;

        const logEntry = document.createElement('div');
        logEntry.style.cssText = `
            padding: 8px;
            margin-bottom: 5px;
            background: white;
            border-radius: 4px;
            box-shadow: 0 1px 3px rgba(0,0,0,0.1);
        `;

        try {
            // Format timestamp
            const timestamp = action.timestamp.toDate();
            const timeString = timestamp.toLocaleString();
            
            // Create entry content
            const content = document.createElement('div');
            content.textContent = `${timeString} - ${action.description}`;
            
            const snapshotId = action.snapshotId;
            if (snapshotId !== 0n) {
                logEntry.addEventListener('click', () => {
                    if (this.clickable.has(logEntry)) this.activateSnapshot(logEntry, snapshotId);
                });
                logEntry.addEventListener('mouseover', () => {
                    if (this.clickable.has(logEntry) && logEntry !== this.selectedEntry) logEntry.style.background = HOVER_BACKGROUND;
                });
                logEntry.addEventListener('mouseout', () => {
                    if (logEntry !== this.selectedEntry) logEntry.style.background = ENTRY_BACKGROUND;
                });
                const entries = this.entriesBySnapshot.get(snapshotId) ?? [];
                entries.push(logEntry);
                this.entriesBySnapshot.set(snapshotId, entries);
            }
            this.setClickable(logEntry, snapshotId !== 0n && this.hasSnapshot(snapshotId));

            logEntry.appendChild(content);
            insertById(logEntries, logEntry, action.id);
        } catch (error) {
            console.error('Error formatting log entry:', error);
            const errorEntry = document.createElement('div');
            errorEntry.textContent = 'Error displaying action';
            errorEntry.style.color = 'red';
            logEntries.appendChild(errorEntry);
        }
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
        // Move the active state to the selected entry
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

        // Reset to current state
        this.onSelect(null);
    }
} 