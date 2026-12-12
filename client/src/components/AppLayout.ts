export interface PanelTab {
    id: string;
    label: string;
    content: HTMLElement;
}

// Full-screen layout: the board fills the main area, and every auxiliary section lives in its own tab.
// Desktop: tabs in a side panel on the right.
// Mobile: tabs in a bottom bar; tapping a tab opens its section as a sheet above the bar,
// and tapping the active tab again closes it. CSS decides which layout applies.
export class AppLayout {
    readonly element: HTMLDivElement;
    private tabButtons = new Map<string, HTMLButtonElement>();
    private panes = new Map<string, HTMLElement>();
    private activeId: string | null = null;

    constructor(board: HTMLElement, tabs: PanelTab[]) {
        this.element = document.createElement('div');
        this.element.className = 'app';

        const panel = document.createElement('div');
        panel.className = 'panel';

        const tabBar = document.createElement('div');
        tabBar.className = 'tab-bar';
        tabBar.setAttribute('role', 'tablist');

        const tabContent = document.createElement('div');
        tabContent.className = 'tab-content';

        for (const tab of tabs) {
            const button = document.createElement('button');
            button.type = 'button';
            button.className = 'tab-button';
            button.textContent = tab.label;
            button.setAttribute('role', 'tab');
            button.addEventListener('click', () => this.onTabClick(tab.id));
            tabBar.appendChild(button);
            this.tabButtons.set(tab.id, button);

            const pane = document.createElement('div');
            pane.className = 'pane';
            pane.setAttribute('role', 'tabpanel');
            pane.hidden = true;
            pane.appendChild(tab.content);
            tabContent.appendChild(pane);
            this.panes.set(tab.id, pane);
        }

        panel.appendChild(tabBar);
        panel.appendChild(tabContent);

        this.element.appendChild(board);
        this.element.appendChild(panel);

        if (tabs.length > 0) {
            this.activate(tabs[0]!.id);
        }
    }

    private onTabClick(id: string) {
        const sheetOpen = this.element.classList.contains('sheet-open');
        if (id === this.activeId && sheetOpen) {
            this.element.classList.remove('sheet-open');
            return;
        }
        this.activate(id);
        this.element.classList.add('sheet-open');
    }

    private activate(id: string) {
        this.activeId = id;
        for (const [tabId, button] of this.tabButtons) {
            const selected = tabId === id;
            button.setAttribute('aria-selected', String(selected));
            button.classList.toggle('active', selected);
        }
        for (const [tabId, pane] of this.panes) {
            pane.hidden = tabId !== id;
        }
    }
}
