import { DbConnection } from '../module_bindings';
import type { Action } from '../module_bindings/types';
import { insertById } from './insertById';

const ENTRY_BACKGROUND = 'white';
const HOVER_BACKGROUND = '#f0f0f0';
const SELECTED_BACKGROUND = '#e8f5e9';

export class ActionLog {
    private logViewer!: HTMLDivElement;
    private logEntries!: HTMLDivElement;
    private selectedEntry: HTMLDivElement | null = null;
    private onSelect: (actionId: bigint | null) => void;

    constructor(container: HTMLElement, dbConnection: DbConnection, onSelect: (actionId: bigint | null) => void) {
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
            
            // If this action has a game state, make it clickable
            if (action.gameState) {
                logEntry.style.cursor = 'pointer';
                logEntry.style.borderLeft = '3px solid #4CAF50';
                
                logEntry.addEventListener('click', () => {
                    this.activateGameState(logEntry, action.id);
                });

                logEntry.addEventListener('mouseover', () => {
                    if (logEntry !== this.selectedEntry) logEntry.style.background = HOVER_BACKGROUND;
                });

                logEntry.addEventListener('mouseout', () => {
                    if (logEntry !== this.selectedEntry) logEntry.style.background = ENTRY_BACKGROUND;
                });
            } else {
                logEntry.style.borderLeft = '3px solid #ccc';
            }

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

    private activateGameState(logEntry: HTMLDivElement, actionId: bigint) {
        // Move the active state to the selected entry
        this.clearSelection();
        this.selectedEntry = logEntry;
        logEntry.style.background = SELECTED_BACKGROUND;

        // Update game state
        this.onSelect(actionId);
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