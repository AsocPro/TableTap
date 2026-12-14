// Form schema v1 from a `my_widget` row's `fields_json` (docs/STEP5_UI_CONTRACT.md, "Form schema").
// Pure functions, no DOM, no imports: WidgetPanel renders with them and
// client/src/__checks__/formSchema.check.ts exercises them.
//
// - parseFormSchema: JSON text -> validated schema (or an error; WidgetPanel then shows "Invalid form")
// - initialValues:   the raw input state for a fresh form (from each field's default)
// - visibleFields:   the fields whose show_if holds for the current values
// - buildArgs:       the submitted args (visible fields only, typed per the contract) or an error

export type FieldType = 'number' | 'text' | 'color' | 'checkbox' | 'select';

export interface ShowIf {
    field: string;
    in: string[];
}

interface FieldBase {
    id: string;
    label: string;
    showIf: ShowIf | null;
}

export interface NumberField extends FieldBase {
    type: 'number';
    default: number;
    min: number | null;
    max: number | null;
    step: number | null;
    integer: boolean;
}

export interface TextField extends FieldBase {
    type: 'text';
    default: string;
    maxLen: number;
}

export interface ColorField extends FieldBase {
    type: 'color';
    default: string;
}

export interface CheckboxField extends FieldBase {
    type: 'checkbox';
    default: boolean;
}

export interface SelectOption {
    value: string;
    label: string;
}

export interface SelectField extends FieldBase {
    type: 'select';
    default: string;
    options: SelectOption[];
}

export type FormField = NumberField | TextField | ColorField | CheckboxField | SelectField;

export interface FormSchema {
    v: 1;
    // Submit button label; "" when the schema has none (the caller picks a fallback)
    submit: string;
    fields: FormField[];
}

// Raw input state by field id: the input's string value, or a checkbox's checked state
export type FormValues = Record<string, string | boolean>;

export type ParseResult = { ok: true; schema: FormSchema } | { ok: false; error: string };
export type ArgsResult =
    | { ok: true; args: Record<string, string | number | boolean>; json: string }
    | { ok: false; error: string; fieldId: string };

export const FIELD_ID_PATTERN = /^[a-z][a-z0-9_]{0,31}$/;
export const COLOR_PATTERN = /^#[0-9a-fA-F]{6}$/;
export const DEFAULT_TEXT_MAX_LEN = 200;
const FIELD_TYPES: readonly string[] = ['number', 'text', 'color', 'checkbox', 'select'];

class SchemaError extends Error {}

function fail(message: string): never {
    throw new SchemaError(message);
}

function isObject(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function optionalNumber(raw: Record<string, unknown>, key: string, where: string): number | null {
    const value = raw[key];
    if (value === undefined || value === null) return null;
    if (typeof value !== 'number' || !Number.isFinite(value)) fail(`${where}: "${key}" must be a number`);
    return value;
}

function optionalString(raw: Record<string, unknown>, key: string, where: string): string | null {
    const value = raw[key];
    if (value === undefined || value === null) return null;
    if (typeof value !== 'string') fail(`${where}: "${key}" must be a string`);
    return value;
}

// Length in Unicode code points, matching Rust's `str::chars().count()`
export function textLength(text: string): number {
    let count = 0;
    for (const _ of text) count++;
    return count;
}

function parseShowIf(raw: unknown, where: string): ShowIf | null {
    if (raw === undefined || raw === null) return null;
    if (!isObject(raw)) fail(`${where}: "show_if" must be an object`);
    const field = raw['field'];
    const values = raw['in'];
    if (typeof field !== 'string' || field === '') fail(`${where}: "show_if.field" must be a field id`);
    if (!Array.isArray(values) || !values.every((v) => typeof v === 'string')) {
        fail(`${where}: "show_if.in" must be a list of strings`);
    }
    return { field, in: values as string[] };
}

function parseField(raw: unknown, index: number): FormField {
    let where = `fields[${index}]`;
    if (!isObject(raw)) fail(`${where} must be an object`);
    const id = raw['id'];
    if (typeof id !== 'string' || !FIELD_ID_PATTERN.test(id)) fail(`${where}: "id" must match [a-z][a-z0-9_]{0,31}`);
    where = `field "${id}"`;
    const type = raw['type'];
    if (typeof type !== 'string' || !FIELD_TYPES.includes(type)) {
        fail(`${where}: "type" must be one of ${FIELD_TYPES.join(', ')}`);
    }
    const label = optionalString(raw, 'label', where) ?? id;
    const showIf = parseShowIf(raw['show_if'], where);
    if (showIf && showIf.field === id) fail(`${where}: "show_if" refers to the field itself`);
    const base = { id, label, showIf };
    const rawDefault = raw['default'];

    switch (type as FieldType) {
        case 'number': {
            const min = optionalNumber(raw, 'min', where);
            const max = optionalNumber(raw, 'max', where);
            const step = optionalNumber(raw, 'step', where);
            const integerRaw = raw['integer'];
            if (integerRaw !== undefined && typeof integerRaw !== 'boolean') fail(`${where}: "integer" must be a boolean`);
            const integer = integerRaw === true;
            if (min !== null && max !== null && min > max) fail(`${where}: "min" is greater than "max"`);
            if (step !== null && step <= 0) fail(`${where}: "step" must be positive`);
            let value: number;
            if (rawDefault === undefined || rawDefault === null) {
                // No default: 0, pulled into [min, max]
                value = Math.min(Math.max(0, min ?? 0), max ?? Infinity);
            } else {
                if (typeof rawDefault !== 'number' || !Number.isFinite(rawDefault)) fail(`${where}: "default" must be a number`);
                value = rawDefault;
            }
            const problem = numberProblem({ ...base, type: 'number', default: value, min, max, step, integer }, value);
            if (problem) fail(`${where}: default ${problem}`);
            return { ...base, type: 'number', default: value, min, max, step, integer };
        }
        case 'text': {
            const maxLenRaw = optionalNumber(raw, 'max_len', where);
            if (maxLenRaw !== null && (!Number.isInteger(maxLenRaw) || maxLenRaw < 0)) {
                fail(`${where}: "max_len" must be a non-negative integer`);
            }
            const maxLen = maxLenRaw ?? DEFAULT_TEXT_MAX_LEN;
            const value = rawDefault ?? '';
            if (typeof value !== 'string') fail(`${where}: "default" must be a string`);
            if (textLength(value) > maxLen) fail(`${where}: default is longer than ${maxLen}`);
            return { ...base, type: 'text', default: value, maxLen };
        }
        case 'color': {
            const value = rawDefault ?? '#000000';
            if (typeof value !== 'string' || !COLOR_PATTERN.test(value)) fail(`${where}: "default" must be #rrggbb`);
            return { ...base, type: 'color', default: value.toLowerCase() };
        }
        case 'checkbox': {
            const value = rawDefault ?? false;
            if (typeof value !== 'boolean') fail(`${where}: "default" must be a boolean`);
            return { ...base, type: 'checkbox', default: value };
        }
        case 'select': {
            const rawOptions = raw['options'];
            if (!Array.isArray(rawOptions) || rawOptions.length === 0) fail(`${where}: "options" must be a non-empty list`);
            const options: SelectOption[] = rawOptions.map((option, i) => {
                if (!isObject(option) || typeof option['value'] !== 'string') {
                    fail(`${where}: options[${i}] needs a string "value"`);
                }
                const optionLabel = optionalString(option, 'label', `${where} options[${i}]`);
                return { value: option['value'], label: optionLabel ?? option['value'] };
            });
            const seen = new Set<string>();
            for (const option of options) {
                if (seen.has(option.value)) fail(`${where}: duplicate option "${option.value}"`);
                seen.add(option.value);
            }
            const value = rawDefault ?? options[0]!.value;
            if (typeof value !== 'string' || !seen.has(value)) fail(`${where}: "default" must be one of the options`);
            return { ...base, type: 'select', default: value, options };
        }
    }
}

export function parseFormSchema(json: string): ParseResult {
    let raw: unknown;
    try {
        raw = JSON.parse(json);
    } catch {
        return { ok: false, error: 'fields_json is not valid JSON' };
    }
    try {
        if (!isObject(raw)) fail('the schema must be a JSON object');
        if (raw['v'] !== 1) fail('unsupported schema version (expected "v": 1)');
        const submit = optionalString(raw, 'submit', 'schema') ?? '';
        const rawFields = raw['fields'];
        if (!Array.isArray(rawFields)) fail('"fields" must be a list');
        const fields = rawFields.map(parseField);
        const ids = new Set<string>();
        for (const field of fields) {
            if (ids.has(field.id)) fail(`duplicate field id "${field.id}"`);
            ids.add(field.id);
        }
        return { ok: true, schema: { v: 1, submit, fields } };
    } catch (e) {
        if (e instanceof SchemaError) return { ok: false, error: e.message };
        throw e;
    }
}

export function initialValues(schema: FormSchema): FormValues {
    const values: FormValues = {};
    for (const field of schema.fields) {
        values[field.id] = field.type === 'checkbox' ? field.default : String(field.default);
    }
    return values;
}

// The value a show_if compares against: the input's string, or "true"/"false" for a checkbox
export function comparableValue(field: FormField, values: FormValues): string {
    const value = values[field.id];
    if (field.type === 'checkbox') return value === true ? 'true' : 'false';
    return typeof value === 'string' ? value : String(field.default);
}

// A field is visible when it has no show_if, or when the field it names exists, is itself
// visible, and has one of the listed values. A hidden field is never submitted, so a field that
// depends on it is hidden too (this is also what a server sees when it evaluates show_if over the
// submitted args). Unknown references and cycles count as hidden.
export function visibleFields(schema: FormSchema, values: FormValues): FormField[] {
    const byId = new Map(schema.fields.map((f) => [f.id, f]));
    const memo = new Map<string, boolean>();
    const visiting = new Set<string>();
    const isVisible = (field: FormField): boolean => {
        const known = memo.get(field.id);
        if (known !== undefined) return known;
        if (visiting.has(field.id)) return false;
        let result = true;
        if (field.showIf) {
            visiting.add(field.id);
            const other = byId.get(field.showIf.field);
            result = !!other && isVisible(other) && field.showIf.in.includes(comparableValue(other, values));
            visiting.delete(field.id);
        }
        memo.set(field.id, result);
        return result;
    };
    return schema.fields.filter(isVisible);
}

function numberProblem(field: NumberField, value: number): string | null {
    if (field.integer && !Number.isInteger(value)) return 'must be a whole number';
    if (field.min !== null && value < field.min) return `must be at least ${field.min}`;
    if (field.max !== null && value > field.max) return `must be at most ${field.max}`;
    return null;
}

// The args for `invoke`: the visible fields only, as number / bool / string / "#rrggbb".
// Every visible field is required; a text field may be "".
export function buildArgs(schema: FormSchema, values: FormValues): ArgsResult {
    const args: Record<string, string | number | boolean> = {};
    for (const field of visibleFields(schema, values)) {
        const raw = values[field.id];
        const err = (message: string): ArgsResult => ({ ok: false, error: `${field.label}: ${message}`, fieldId: field.id });
        if (field.type === 'checkbox') {
            args[field.id] = raw === true;
            continue;
        }
        if (typeof raw !== 'string') return err('missing value');
        switch (field.type) {
            case 'number': {
                const text = raw.trim();
                const value = text === '' ? NaN : Number(text);
                if (!Number.isFinite(value)) return err('enter a number');
                const problem = numberProblem(field, value);
                if (problem) return err(problem);
                args[field.id] = value;
                break;
            }
            case 'text':
                if (textLength(raw) > field.maxLen) return err(`at most ${field.maxLen} characters`);
                args[field.id] = raw;
                break;
            case 'color':
                if (!COLOR_PATTERN.test(raw)) return err('must be a color like #rrggbb');
                args[field.id] = raw.toLowerCase();
                break;
            case 'select':
                if (!field.options.some((o) => o.value === raw)) return err('choose one of the options');
                args[field.id] = raw;
                break;
        }
    }
    return { ok: true, args, json: JSON.stringify(args) };
}
