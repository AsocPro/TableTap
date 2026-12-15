export interface PanelTab {
    id: string;
    label: string;
    content: HTMLElement;
}

interface TabParts {
    button: HTMLButtonElement;
    pane: HTMLDivElement;
}

// Full-screen layout: the board fills the main area, and every auxiliary section lives in its own tab.
// Desktop: tabs in a side panel on the right.
// Mobile: tabs in a bottom bar; tapping a tab opens its section as a sheet above the bar,
// and tapping the active tab again closes it. CSS decides which layout applies.
// The tab list can change at any time with setTabs() (server-described panels come and go).
export class AppLayout {
    readonly element: HTMLDivElement;
    private tabBar: HTMLDivElement;
    private tabContent: HTMLDivElement;
    private tabs = new Map<string, TabParts>();
    private activeId: string | null = null;
    // Until the user picks a tab, the first tab is the active one (server panels arrive
    // after the built-in tabs and go in front of them)
    private userChose = false;

    constructor(board: HTMLElement, tabs: PanelTab[]) {
        this.element = document.createElement('div');
        this.element.className = 'app';

        const panel = document.createElement('div');
        panel.className = 'panel';

        this.tabBar = document.createElement('div');
        this.tabBar.className = 'tab-bar';
        this.tabBar.setAttribute('role', 'tablist');

        this.tabContent = document.createElement('div');
        this.tabContent.className = 'tab-content';

        panel.appendChild(this.tabBar);
        panel.appendChild(this.tabContent);

        this.element.appendChild(board);
        this.element.appendChild(panel);

        this.setTabs(tabs);
    }

    // Replace the tab list, in the given order. Tabs whose id stays keep their button and pane
    // (content that is still the same element is not re-attached, so focus and typed input
    // survive). The active tab stays active if the user picked it and its id is still present;
    // otherwise the first tab becomes active (the mobile sheet closes if the active tab went away).
    setTabs(tabs: readonly PanelTab[]) {
        const next = new Map<string, TabParts>();
        for (const tab of tabs) {
            if (next.has(tab.id)) continue; // duplicate id: the first one wins
            const parts = this.tabs.get(tab.id) ?? this.createTab(tab.id);
            parts.button.textContent = tab.label;
            if (parts.pane.firstChild !== tab.content || parts.pane.childNodes.length !== 1) {
                parts.pane.replaceChildren(tab.content);
            }
            next.set(tab.id, parts);
        }
        for (const [id, parts] of this.tabs) {
            if (!next.has(id)) {
                parts.button.remove();
                parts.pane.remove();
            }
        }
        this.tabs = next;

        // Put buttons and panes in order, moving only the ones that are out of place
        let button: Element | null = this.tabBar.firstElementChild;
        let pane: Element | null = this.tabContent.firstElementChild;
        for (const parts of next.values()) {
            if (parts.button === button) button = button.nextElementSibling;
            else this.tabBar.insertBefore(parts.button, button);
            if (parts.pane === pane) pane = pane.nextElementSibling;
            else this.tabContent.insertBefore(parts.pane, pane);
        }

        if (this.activeId !== null && next.has(this.activeId) && this.userChose) {
            this.activate(this.activeId);
        } else if (!this.userChose && this.activeId !== null && next.has(this.activeId)) {
            const first = next.keys().next();
            this.activate(first.done ? null : first.value);
        } else {
            this.element.classList.remove('sheet-open');
            const first = next.keys().next();
            this.activate(first.done ? null : first.value);
        }
    }

    private createTab(id: string): TabParts {
        const button = document.createElement('button');
        button.type = 'button';
        button.className = 'tab-button';
        button.setAttribute('role', 'tab');
        button.dataset.tabId = id;
        button.addEventListener('click', () => this.onTabClick(id));

        const pane = document.createElement('div');
        pane.className = 'pane';
        pane.setAttribute('role', 'tabpanel');
        pane.dataset.tabId = id;
        pane.hidden = true;
        return { button, pane };
    }

    private onTabClick(id: string) {
        this.userChose = true;
        const sheetOpen = this.element.classList.contains('sheet-open');
        if (id === this.activeId && sheetOpen) {
            this.element.classList.remove('sheet-open');
            return;
        }
        this.activate(id);
        this.element.classList.add('sheet-open');
    }

    private activate(id: string | null) {
        this.activeId = id;
        for (const [tabId, { button, pane }] of this.tabs) {
            const selected = tabId === id;
            button.setAttribute('aria-selected', String(selected));
            button.classList.toggle('active', selected);
            pane.hidden = !selected;
        }
    }
}
