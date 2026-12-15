import {
    buildArgs, initialValues, parseFormSchema, visibleFields,
    type FormField, type FormSchema, type FormValues,
} from './formSchema';

// One `my_widget` row (docs/STEP5_UI_CONTRACT.md, "Views"). Structural, so the generated
// binding row type can be passed straight in once it exists; extra columns are ignored.
export interface WidgetRow {
    readonly id: bigint;
    readonly panelId: bigint;
    readonly order: number;
    readonly kind: { readonly tag: string }; // Button | Toggle | Form | Text
    readonly label: string;
    readonly actionId: string;
    readonly argsJson: string;
    readonly fieldsJson: string;
    readonly text: string;
    readonly enabled: boolean;
    readonly confirm: string;
    readonly style: { readonly tag: string }; // Default | Primary | Danger
    readonly tool: string;
    readonly active: boolean;
}

// Calls the `invoke` reducer for this game; rejects with the reducer's error
export type InvokeFn = (actionId: string, argsJson: string) => Promise<void>;
export type ConfirmFn = (message: string) => boolean;

interface WidgetView {
    readonly element: HTMLElement;
    update(row: WidgetRow): void;
}

function errorMessage(e: unknown): string {
    if (e instanceof Error) return e.message;
    return typeof e === 'string' ? e : 'Action failed';
}

// Fixed args as sent: "" means {} (the server treats them the same)
function fixedArgs(row: WidgetRow): string {
    return row.argsJson === '' ? '{}' : row.argsJson;
}

// Shared by every widget kind: wrapper, optional help text, inline error, and the
// confirm -> invoke -> show error sequence (one call in flight per widget).
abstract class BaseWidget implements WidgetView {
    readonly element: HTMLDivElement;
    protected row: WidgetRow;
    protected busy = false;
    private help: HTMLParagraphElement;
    private error: HTMLParagraphElement;

    constructor(row: WidgetRow, protected ctx: PanelContext) {
        this.row = row;
        this.element = document.createElement('div');
        this.element.className = 'widget';
        this.help = document.createElement('p');
        this.help.className = 'widget-help';
        this.error = document.createElement('p');
        this.error.className = 'widget-error';
        this.error.setAttribute('role', 'alert');
        this.error.hidden = true;
    }

    // Subclasses call this once their own content is in place
    protected finishLayout() {
        this.element.append(this.help, this.error);
        this.applyCommon(this.row);
        this.render();
    }

    private applyCommon(row: WidgetRow) {
        this.element.dataset.widgetId = row.id.toString();
        this.element.dataset.kind = row.kind.tag;
        this.element.classList.toggle('widget-disabled', !row.enabled);
        this.help.textContent = row.text;
        this.help.hidden = row.text === '';
    }

    update(row: WidgetRow) {
        this.row = row;
        this.applyCommon(row);
        this.render();
    }

    protected abstract render(): void;

    protected showError(message: string) {
        this.error.textContent = message;
        this.error.hidden = message === '';
    }

    protected async act(argsJson: string) {
        if (this.busy || !this.row.enabled) return;
        if (this.row.confirm !== '' && !this.ctx.confirm(this.row.confirm)) return;
        this.showError('');
        this.busy = true;
        this.render();
        try {
            await this.ctx.invoke(this.row.actionId, argsJson);
        } catch (e) {
            this.showError(errorMessage(e));
        } finally {
            this.busy = false;
            this.render();
        }
    }
}

function styleClass(row: WidgetRow): string {
    return `widget-style-${row.style.tag.toLowerCase()}`;
}

class ButtonWidget extends BaseWidget {
    private button = document.createElement('button');

    constructor(row: WidgetRow, ctx: PanelContext, private toggle: boolean) {
        super(row, ctx);
        this.button.type = 'button';
        this.button.addEventListener('click', () => void this.act(fixedArgs(this.row)));
        this.element.appendChild(this.button);
        this.finishLayout();
    }

    protected render() {
        const row = this.row;
        this.button.textContent = row.label;
        this.button.className = `widget-button ${styleClass(row)}`;
        this.button.disabled = !row.enabled || this.busy;
        if (this.toggle) {
            this.button.setAttribute('aria-pressed', String(row.active));
        } else {
            this.button.removeAttribute('aria-pressed');
        }
    }
}

// Text: `\n` in `text` is a line break (CSS `white-space: pre-line`, text set with
// textContent). A Text widget with a non-empty `label` is a collapsible section: a <details>
// (closed at first) whose <summary> is the label and whose body is the text. Whether it is
// open is view-only state: it survives row updates and is never sent to the server.
class TextWidget implements WidgetView {
    readonly element: HTMLElement;
    private body: HTMLElement;
    private summary: HTMLElement | null = null;

    constructor(row: WidgetRow) {
        if (row.label !== '') {
            const details = document.createElement('details');
            details.className = 'widget widget-section';
            this.summary = document.createElement('summary');
            this.summary.className = 'widget-section-summary';
            this.body = document.createElement('p');
            this.body.className = 'widget-text';
            details.append(this.summary, this.body);
            this.element = details;
        } else {
            this.element = this.body = document.createElement('p');
            this.element.className = 'widget widget-text';
        }
        this.update(row);
    }

    // A label appearing or disappearing needs another element: WidgetPanel recreates the view
    // (viewKind)
    update(row: WidgetRow) {
        this.element.dataset.widgetId = row.id.toString();
        this.element.dataset.kind = row.kind.tag;
        if (this.summary) this.summary.textContent = row.label;
        this.body.textContent = row.text;
    }
}

interface FieldControl {
    field: FormField;
    wrapper: HTMLElement;
    input: HTMLInputElement | HTMLSelectElement;
}

// A form built from fields_json. Inputs are rebuilt only when fields_json changes; typed
// values survive any other row update (label, enabled, help text, ...), and survive a schema
// change for fields whose id and type stay the same.
class FormWidget extends BaseWidget {
    private title = document.createElement('div');
    private form = document.createElement('form');
    private fieldsBox = document.createElement('div');
    private submit = document.createElement('button');
    private invalid = document.createElement('p');
    private fieldsJson: string | null = null;
    private schema: FormSchema | null = null;
    private values: FormValues = {};
    private controls: FieldControl[] = [];

    constructor(row: WidgetRow, ctx: PanelContext) {
        super(row, ctx);
        this.title.className = 'widget-form-title';
        this.form.className = 'widget-form';
        this.form.noValidate = true; // hidden fields must not block submit; buildArgs validates
        this.fieldsBox.className = 'widget-form-fields';
        this.submit.type = 'submit';
        this.invalid.className = 'widget-error';
        this.invalid.textContent = 'Invalid form';
        this.form.append(this.fieldsBox, this.submit);
        this.form.addEventListener('submit', (e) => {
            e.preventDefault();
            this.onSubmit();
        });
        this.form.addEventListener('input', (e) => {
            if (e.target instanceof Element) e.target.removeAttribute('aria-invalid');
            this.readInputs();
        });
        this.form.addEventListener('change', () => this.readInputs());
        this.element.append(this.title, this.form, this.invalid);
        this.finishLayout();
    }

    protected render() {
        const row = this.row;
        if (row.fieldsJson !== this.fieldsJson) this.rebuild(row.fieldsJson);
        this.title.textContent = row.label;
        this.title.hidden = row.label === '';
        this.submit.textContent = this.schema?.submit || row.label || 'Submit';
        this.submit.className = `widget-button ${styleClass(row)}`;
        const disabled = !row.enabled || this.busy || this.schema === null;
        this.submit.disabled = disabled;
        for (const control of this.controls) control.input.disabled = !row.enabled;
    }

    private rebuild(fieldsJson: string) {
        this.fieldsJson = fieldsJson;
        const parsed = parseFormSchema(fieldsJson);
        if (!parsed.ok) console.warn(`Widget ${this.row.id}: invalid fields_json: ${parsed.error}`);
        const schema = parsed.ok ? parsed.schema : null;
        const oldFields = new Map((this.schema?.fields ?? []).map((f) => [f.id, f]));
        const oldValues = this.values;
        this.schema = schema;
        this.controls = [];
        this.fieldsBox.replaceChildren();
        this.form.hidden = schema === null;
        this.invalid.hidden = schema !== null;
        if (!schema) {
            this.values = {};
            return;
        }
        this.values = initialValues(schema);
        for (const field of schema.fields) {
            const old = oldFields.get(field.id);
            const kept = oldValues[field.id];
            if (old && old.type === field.type && kept !== undefined
                && (field.type !== 'select' || field.options.some((o) => o.value === kept))) {
                this.values[field.id] = kept;
            }
            const control = this.buildControl(field);
            this.controls.push(control);
            this.fieldsBox.appendChild(control.wrapper);
        }
        this.applyVisibility();
    }

    private buildControl(field: FormField): FieldControl {
        const inputId = `widget-${this.row.id}-${field.id}`;
        const wrapper = document.createElement('div');
        wrapper.className = `widget-field widget-field-${field.type}`;
        const label = document.createElement('label');
        label.htmlFor = inputId;
        label.textContent = field.label;
        const value = this.values[field.id];
        let input: HTMLInputElement | HTMLSelectElement;
        if (field.type === 'select') {
            const select = document.createElement('select');
            for (const option of field.options) select.appendChild(new Option(option.label, option.value));
            select.value = String(value);
            input = select;
        } else {
            const el = document.createElement('input');
            switch (field.type) {
                case 'number':
                    el.type = 'number';
                    if (field.min !== null) el.min = String(field.min);
                    if (field.max !== null) el.max = String(field.max);
                    el.step = field.step !== null ? String(field.step) : field.integer ? '1' : 'any';
                    el.inputMode = field.integer ? 'numeric' : 'decimal';
                    break;
                case 'text':
                    el.type = 'text';
                    el.maxLength = field.maxLen;
                    break;
                case 'color':
                    el.type = 'color';
                    break;
                case 'checkbox':
                    el.type = 'checkbox';
                    break;
            }
            if (field.type === 'checkbox') el.checked = value === true;
            else el.value = String(value);
            input = el;
        }
        input.id = inputId;
        input.name = field.id;
        if (field.type === 'checkbox') wrapper.append(input, label);
        else wrapper.append(label, input);
        return { field, wrapper, input };
    }

    private readInputs() {
        for (const { field, input } of this.controls) {
            this.values[field.id] = field.type === 'checkbox' ? (input as HTMLInputElement).checked : input.value;
        }
        this.applyVisibility();
    }

    private applyVisibility() {
        if (!this.schema) return;
        const visible = new Set(visibleFields(this.schema, this.values).map((f) => f.id));
        for (const control of this.controls) control.wrapper.hidden = !visible.has(control.field.id);
    }

    private onSubmit() {
        if (!this.schema) return;
        this.readInputs();
        const result = buildArgs(this.schema, this.values);
        for (const control of this.controls) {
            if (!result.ok && control.field.id === result.fieldId) control.input.setAttribute('aria-invalid', 'true');
            else control.input.removeAttribute('aria-invalid');
        }
        if (!result.ok) {
            this.showError(result.error);
            return;
        }
        void this.act(result.json);
    }
}

interface PanelContext {
    invoke: InvokeFn;
    confirm: ConfirmFn;
}

interface Entry {
    kind: string;
    row: WidgetRow;
    view: WidgetView;
}

function sameRow(a: WidgetRow, b: WidgetRow): boolean {
    return a.order === b.order && a.kind.tag === b.kind.tag && a.label === b.label
        && a.actionId === b.actionId && a.argsJson === b.argsJson && a.fieldsJson === b.fieldsJson
        && a.text === b.text && a.enabled === b.enabled && a.confirm === b.confirm
        && a.style.tag === b.style.tag && a.tool === b.tool && a.active === b.active;
}

// The kind of view a row needs; a labelled Text (a collapsible section) is its own view kind
function viewKind(row: WidgetRow): string {
    return row.kind.tag === 'Text' && row.label !== '' ? 'TextSection' : row.kind.tag;
}

function compareRows(a: WidgetRow, b: WidgetRow): number {
    if (a.order !== b.order) return a.order - b.order;
    return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
}

// Renders one panel's widgets (docs/STEP5_UI_CONTRACT.md, "Client"). Feed it the panel's
// current `my_widget` rows with setWidgets() on every change; it updates in place, keyed by
// widget id, so focus and in-progress form input survive rows that re-arrive.
// All server text goes through textContent.
export class WidgetPanel {
    readonly element: HTMLDivElement;
    private entries = new Map<bigint, Entry>();
    private ctx: PanelContext;

    constructor(invoke: InvokeFn, confirm: ConfirmFn = (message) => window.confirm(message)) {
        this.ctx = { invoke, confirm };
        this.element = document.createElement('div');
        this.element.className = 'widget-panel';
    }

    // Replace the panel's widgets with `rows` (any order; rows of other panels are the caller's
    // business to filter out). Unchanged rows keep their DOM untouched.
    setWidgets(rows: readonly WidgetRow[]) {
        const sorted = [...rows].sort(compareRows);
        const seen = new Set<bigint>();
        for (const row of sorted) {
            seen.add(row.id);
            const entry = this.entries.get(row.id);
            if (!entry || entry.kind !== viewKind(row)) {
                entry?.view.element.remove();
                this.entries.set(row.id, { kind: viewKind(row), row, view: this.createView(row) });
            } else if (!sameRow(entry.row, row)) {
                entry.row = row;
                entry.view.update(row);
            }
        }
        for (const [id, entry] of this.entries) {
            if (!seen.has(id)) {
                entry.view.element.remove();
                this.entries.delete(id);
            }
        }
        // Reorder by moving only misplaced elements, so a focused input is not detached needlessly
        let expected: Element | null = this.element.firstElementChild;
        for (const row of sorted) {
            const element = this.entries.get(row.id)!.view.element;
            if (element === expected) {
                expected = expected.nextElementSibling;
            } else {
                this.element.insertBefore(element, expected);
            }
        }
    }

    private createView(row: WidgetRow): WidgetView {
        switch (row.kind.tag) {
            case 'Button': return new ButtonWidget(row, this.ctx, false);
            case 'Toggle': return new ButtonWidget(row, this.ctx, true);
            case 'Form': return new FormWidget(row, this.ctx);
            case 'Text': return new TextWidget(row);
            default: {
                // A kind added on the server before this client knows it
                const view = new TextWidget({ ...row, label: '', text: '' });
                view.element.hidden = true;
                return view;
            }
        }
    }
}
