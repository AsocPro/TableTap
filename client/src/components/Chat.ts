import { DbConnection } from '../module_bindings';
import { logKind, onLogEntries, sendChat, type LogEntryRow } from '../net';
import { logReducerError } from '../reducerErrors';
import { insertById } from './insertById';

// Chat tab: this game's `log_entry` rows of kind Chat (the newest MAX_MESSAGES), and a
// message box that calls `chat_message`. Messages are user input: text only.
export class Chat {
    private container: HTMLDivElement;
    private dbConnection: DbConnection;
    private messageContainer!: HTMLDivElement;
    private messageInput!: HTMLInputElement;
    private sendButton!: HTMLButtonElement;
    private MAX_MESSAGES = 100;
    private game_id: bigint;

    constructor(container: HTMLDivElement, dbConnection: DbConnection, game_id: bigint) {
        this.container = container;
        this.dbConnection = dbConnection;
        this.game_id = game_id;
        this.createChatInterface();
        this.setupMessageListener();
    }

    private createChatInterface() {
        // Create chat container
        const chatContainer = document.createElement('div');
        chatContainer.style.height = '100%';
        chatContainer.style.display = 'flex';
        chatContainer.style.flexDirection = 'column';
        chatContainer.style.backgroundColor = '#fff';

        // Create title
        const title = document.createElement('h3');
        title.textContent = 'Chat';
        title.style.margin = '0';
        title.style.padding = '10px';
        title.style.borderBottom = '1px solid #eee';

        // Create message container
        this.messageContainer = document.createElement('div');
        this.messageContainer.style.flexGrow = '1';
        this.messageContainer.style.overflowY = 'auto';
        this.messageContainer.style.padding = '10px';
        this.messageContainer.style.display = 'flex';
        this.messageContainer.style.flexDirection = 'column'; // Oldest first, newest at bottom

        // Create input container
        const inputContainer = document.createElement('div');
        inputContainer.style.padding = '10px';
        inputContainer.style.borderTop = '1px solid #eee';
        inputContainer.style.display = 'flex';
        inputContainer.style.gap = '10px';

        // Create message input
        this.messageInput = document.createElement('input');
        this.messageInput.type = 'text';
        this.messageInput.placeholder = 'Type a message...';
        this.messageInput.style.flexGrow = '1';
        this.messageInput.style.padding = '8px';
        this.messageInput.style.border = '1px solid #ddd';
        this.messageInput.style.borderRadius = '4px';

        // Create send button
        this.sendButton = document.createElement('button');
        this.sendButton.textContent = 'Send';
        this.sendButton.style.padding = '8px 16px';
        this.sendButton.style.backgroundColor = '#3498db';
        this.sendButton.style.color = 'white';
        this.sendButton.style.border = 'none';
        this.sendButton.style.borderRadius = '4px';
        this.sendButton.style.cursor = 'pointer';

        // Add event listeners
        this.sendButton.addEventListener('click', () => this.sendMessage());
        this.messageInput.addEventListener('keypress', (e) => {
            if (e.key === 'Enter') {
                this.sendMessage();
            }
        });

        // Assemble the interface
        inputContainer.appendChild(this.messageInput);
        inputContainer.appendChild(this.sendButton);
        chatContainer.appendChild(title);
        chatContainer.appendChild(this.messageContainer);
        chatContainer.appendChild(inputContainer);
        this.container.appendChild(chatContainer);
    }

    private setupMessageListener() {
        onLogEntries(this.dbConnection, {
            insert: (row) => {
                if (row.gameId === this.game_id && logKind(row) === 'Chat') this.addMessage(row);
            },
            delete: (row) => {
                this.messageContainer.querySelector(`[data-action-id="${row.id}"]`)?.remove();
            },
        });
    }

    private sendMessage() {
        const message = this.messageInput.value.trim();
        if (message) {
            sendChat(this.dbConnection, this.game_id, message).catch(logReducerError);
            this.messageInput.value = '';
        }
    }

    private addMessage(entry: LogEntryRow) {
        const messageElement = document.createElement('div');
        messageElement.className = 'chat-message';
        messageElement.style.padding = '8px';
        messageElement.style.marginBottom = '5px';
        messageElement.style.backgroundColor = '#f8f9fa';
        messageElement.style.borderRadius = '4px';
        messageElement.style.maxWidth = '80%';

        // Format timestamp
        const timestamp = entry.at.toDate();
        const timeString = timestamp.toLocaleTimeString();

        // Create message content. Chat text is user input: only ever set it as text.
        const timeElement = document.createElement('div');
        timeElement.style.fontSize = '0.8em';
        timeElement.style.color = '#666';
        timeElement.style.marginBottom = '4px';
        timeElement.textContent = timeString;
        const textElement = document.createElement('div');
        textElement.textContent = entry.text;
        textElement.style.whiteSpace = 'pre-wrap';
        textElement.style.overflowWrap = 'anywhere';
        messageElement.append(timeElement, textElement);

        // Add to message container in id order (subscription rows can arrive in any order)
        insertById(this.messageContainer, messageElement, entry.id);

        // Scroll to bottom
        this.messageContainer.scrollTop = this.messageContainer.scrollHeight;

        // Limit number of messages
        while (this.messageContainer.children.length > this.MAX_MESSAGES) {
            this.messageContainer.removeChild(this.messageContainer.firstChild!);
        }
    }
} 