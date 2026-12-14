// Self-contained checks for components/formSchema.ts (no test framework in this repo).
// Run from client/:  bun src/__checks__/formSchema.check.ts
// (Node >= 22.18 also works: node src/__checks__/formSchema.check.ts)
// Prints one line per check and throws on the first failure.

import {
    buildArgs, initialValues, parseFormSchema, visibleFields,
    type FormSchema, type FormValues,
} from '../components/formSchema.ts';

let passed = 0;

function check(name: string, condition: boolean, detail?: unknown) {
    if (!condition) {
        throw new Error(`FAIL ${name}${detail === undefined ? '' : `: ${JSON.stringify(detail)}`}`);
    }
    passed++;
    console.log(`ok   ${name}`);
}

function equal(name: string, actual: unknown, expected: unknown) {
    const a = JSON.stringify(actual);
    const e = JSON.stringify(expected);
    check(name, a === e, { actual, expected });
}

function parsed(json: string): FormSchema {
    const result = parseFormSchema(json);
    if (!result.ok) throw new Error(`FAIL parse: ${result.error}`);
    return result.schema;
}

function ids(schema: FormSchema, values: FormValues): string[] {
    return visibleFields(schema, values).map((f) => f.id);
}

// ---------- The contract's example schema (docs/STEP5_UI_CONTRACT.md, "Form schema") ----------

const CONTRACT_EXAMPLE = `{ "v": 1, "submit": "Add", "fields": [
  { "id": "layer", "type": "select", "label": "Add type", "default": "unit",
    "options": [ {"value":"unit","label":"Unit"}, {"value":"terrain","label":"Terrain"} ] },
  { "id": "x", "type": "number", "label": "x", "default": 100, "min": 0, "max": 600, "step": 1, "integer": true,
    "show_if": { "field": "shape", "in": ["Circle", "Rectangle"] } },
  { "id": "traversable", "type": "checkbox", "label": "Traversable", "default": false,
    "show_if": { "field": "layer", "in": ["terrain"] } } ] }`;

{
    const schema = parsed(CONTRACT_EXAMPLE);
    equal('example: submit label', schema.submit, 'Add');
    equal('example: field ids', schema.fields.map((f) => f.id), ['layer', 'x', 'traversable']);
    const values = initialValues(schema);
    equal('example: initial values', values, { layer: 'unit', x: '100', traversable: false });
    // The example's `x` depends on a `shape` field the excerpt does not define: hidden
    equal('example: unknown show_if field hides x', ids(schema, values), ['layer']);
    equal('example: args for unit', buildArgs(schema, values), { ok: true, args: { layer: 'unit' }, json: '{"layer":"unit"}' });
    values['layer'] = 'terrain';
    equal('example: traversable shown for terrain', ids(schema, values), ['layer', 'traversable']);
    values['traversable'] = true;
    const args = buildArgs(schema, values);
    equal('example: terrain args', args.ok && args.json, '{"layer":"terrain","traversable":true}');
}

// ---------- None "Add shape" (STEP5 None table), matching the old setup tab; size/width/height/thickness min 1 as on the server (clarification 7) ----------

const shapeIn = (...shapes: string[]) => ({ field: 'shape', in: shapes });
const coord = (id: string, def: number, max: number, show: object, min = 0) =>
    ({ id, type: 'number', label: id, default: def, min, max, step: 1, integer: true, show_if: show });
const BOARD_W = 600;
const BOARD_H = 400;
const BOARD_MAX = Math.max(BOARD_W, BOARD_H);
const LINE_POLY = shapeIn('Line', 'Polygon');

export const NONE_ADD_SHAPE_SCHEMA = {
    v: 1,
    submit: 'Add',
    fields: [
        { id: 'layer', type: 'select', label: 'Add type', default: 'unit', options: [
            { value: 'unit', label: 'Unit' }, { value: 'terrain', label: 'Terrain' },
            { value: 'underlay', label: 'Underlay' }, { value: 'overlay', label: 'Overlay' }] },
        { id: 'shape', type: 'select', label: 'Shape Type', default: 'Circle', options: [
            { value: 'Circle', label: 'Circle' }, { value: 'Rectangle', label: 'Rectangle' },
            { value: 'Line', label: 'Line' }, { value: 'Polygon', label: 'Polygon' }] },
        coord('x', 100, BOARD_W, shapeIn('Circle', 'Rectangle')),
        coord('y', 100, BOARD_H, shapeIn('Circle', 'Rectangle')),
        coord('x1', 100, BOARD_W, LINE_POLY),
        coord('y1', 100, BOARD_H, LINE_POLY),
        coord('x2', 200, BOARD_W, LINE_POLY),
        coord('y2', 200, BOARD_H, LINE_POLY),
        coord('x3', 300, BOARD_W, shapeIn('Polygon')),
        coord('y3', 300, BOARD_H, shapeIn('Polygon')),
        coord('size', 28, BOARD_MAX, shapeIn('Circle'), 1),
        coord('width', 100, BOARD_MAX, shapeIn('Rectangle'), 1),
        coord('height', 50, BOARD_MAX, shapeIn('Rectangle'), 1),
        coord('thickness', 1, BOARD_MAX, LINE_POLY, 1),
        { id: 'color', type: 'color', label: 'color', default: '#3498db' },
        { id: 'traversable', type: 'checkbox', label: 'Traversable', default: false, show_if: { field: 'layer', in: ['terrain'] } },
    ],
};

{
    const schema = parsed(JSON.stringify(NONE_ADD_SHAPE_SCHEMA));
    const values = initialValues(schema);

    // The old setup tab's generateFields(): the field set per shape, in the same order, after the two selects
    const expected: Record<string, string[]> = {
        Circle: ['x', 'y', 'size', 'color'],
        Rectangle: ['x', 'y', 'width', 'height', 'color'],
        Line: ['x1', 'y1', 'x2', 'y2', 'thickness', 'color'],
        Polygon: ['x1', 'y1', 'x2', 'y2', 'x3', 'y3', 'thickness', 'color'],
    };
    for (const layer of ['unit', 'terrain', 'underlay', 'overlay']) {
        for (const shape of Object.keys(expected)) {
            values['layer'] = layer;
            values['shape'] = shape;
            const want = ['layer', 'shape', ...expected[shape]!, ...(layer === 'terrain' ? ['traversable'] : [])];
            equal(`none add: ${layer}/${shape} fields`, ids(schema, values), want);
            check(`none add: ${layer}/${shape} builds args`, buildArgs(schema, values).ok);
        }
    }

    // The old setup tab's defaults
    const fresh = initialValues(schema);
    const circle = buildArgs(schema, fresh);
    equal('none add: default Circle unit args', circle.ok && circle.args,
        { layer: 'unit', shape: 'Circle', x: 100, y: 100, size: 28, color: '#3498db' });
    fresh['shape'] = 'Rectangle';
    const rect = buildArgs(schema, fresh);
    equal('none add: Rectangle defaults', rect.ok && rect.args,
        { layer: 'unit', shape: 'Rectangle', x: 100, y: 100, width: 100, height: 50, color: '#3498db' });
    fresh['shape'] = 'Line';
    const line = buildArgs(schema, fresh);
    equal('none add: Line defaults', line.ok && line.args,
        { layer: 'unit', shape: 'Line', x1: 100, y1: 100, x2: 200, y2: 200, thickness: 1, color: '#3498db' });
    fresh['shape'] = 'Polygon';
    fresh['layer'] = 'terrain';
    const poly = buildArgs(schema, fresh);
    equal('none add: Polygon terrain defaults', poly.ok && poly.args,
        { layer: 'terrain', shape: 'Polygon', x1: 100, y1: 100, x2: 200, y2: 200, x3: 300, y3: 300, thickness: 1, color: '#3498db', traversable: false });

    // Hidden fields are not submitted even if they hold bad values
    const hiddenBad = initialValues(schema);
    hiddenBad['x1'] = 'not a number';
    check('none add: hidden invalid field is ignored', buildArgs(schema, hiddenBad).ok);

    // Arg typing and validation
    const v = initialValues(schema);
    v['x'] = '-5';
    const neg = buildArgs(schema, v);
    check('none add: x = -5 rejected', !neg.ok && neg.fieldId === 'x', neg);
    v['x'] = '601';
    check('none add: x above board width rejected', !buildArgs(schema, v).ok);
    {
        const zero = initialValues(schema);
        zero['size'] = '0';
        const r = buildArgs(schema, zero);
        check('none add: size 0 rejected (min 1, as on the server)', !r.ok && r.fieldId === 'size', r);
    }
    v['x'] = '12.5';
    check('none add: non-integer rejected', !buildArgs(schema, v).ok);
    v['x'] = '';
    const empty = buildArgs(schema, v);
    check('none add: empty number rejected (required)', !empty.ok && empty.error.includes('number'), empty);
    v['x'] = ' 42 ';
    const trimmed = buildArgs(schema, v);
    check('none add: number is a JSON number', trimmed.ok && trimmed.args['x'] === 42 && trimmed.json.includes('"x":42'), trimmed);
    v['color'] = '#ABCDEF';
    const upper = buildArgs(schema, v);
    check('none add: color normalized to lower #rrggbb', upper.ok && upper.args['color'] === '#abcdef', upper);
    v['color'] = 'blue';
    check('none add: color name rejected', !buildArgs(schema, v).ok);
    v['color'] = '#3498db';
    v['shape'] = 'Hexagon';
    check('none add: unknown select value rejected', !buildArgs(schema, v).ok);
}

// ---------- show_if details ----------

{
    const schema = parsed(JSON.stringify({ v: 1, fields: [
        { id: 'mode', type: 'select', options: [{ value: 'a' }, { value: 'b' }] },
        { id: 'adv', type: 'checkbox', show_if: { field: 'mode', in: ['b'] } },
        { id: 'detail', type: 'text', show_if: { field: 'adv', in: ['true'] } },
        { id: 'basic', type: 'text', show_if: { field: 'adv', in: ['false'] } },
    ] }));
    equal('show_if: defaults (label falls back to id)', schema.fields.map((f) => f.label), ['mode', 'adv', 'detail', 'basic']);
    const values = initialValues(schema);
    equal('show_if: first option is the select default', values['mode'], 'a');
    equal('show_if: dependent of a hidden field is hidden', ids(schema, values), ['mode']);
    values['mode'] = 'b';
    equal('show_if: checkbox compares as "false"', ids(schema, values), ['mode', 'adv', 'basic']);
    values['adv'] = true;
    equal('show_if: checkbox compares as "true"', ids(schema, values), ['mode', 'adv', 'detail']);
    const args = buildArgs(schema, values);
    equal('show_if: empty text is allowed', args.ok && args.json, '{"mode":"b","adv":true,"detail":""}');

    const cyclic = parsed(JSON.stringify({ v: 1, fields: [
        { id: 'a', type: 'text', show_if: { field: 'b', in: [''] } },
        { id: 'b', type: 'text', show_if: { field: 'a', in: [''] } },
        { id: 'c', type: 'text' },
    ] }));
    equal('show_if: cycles are hidden', ids(cyclic, initialValues(cyclic)), ['c']);
}

// ---------- Text, number details ----------

{
    const schema = parsed(JSON.stringify({ v: 1, fields: [
        { id: 'note', type: 'text', max_len: 3 },
        { id: 'ratio', type: 'number', default: 0.5, min: 0, max: 1 },
    ] }));
    const values = initialValues(schema);
    values['note'] = '😀😀😀'; // 3 code points, 6 UTF-16 units
    check('text: max_len counts code points', buildArgs(schema, values).ok);
    values['note'] = 'abcd';
    check('text: over max_len rejected', !buildArgs(schema, values).ok);
    values['note'] = 'ab';
    values['ratio'] = '0.25';
    const args = buildArgs(schema, values);
    equal('number: non-integer field keeps fractions', args.ok && args.args['ratio'], 0.25);
    const defaults = parsed(JSON.stringify({ v: 1, fields: [{ id: 't', type: 'text' }, { id: 'n', type: 'number', min: 5 }, { id: 'c', type: 'color' }] }));
    equal('defaults: text max_len 200, number min, color black',
        [(defaults.fields[0] as { maxLen: number }).maxLen, initialValues(defaults)], [200, { t: '', n: '5', c: '#000000' }]);
}

// ---------- Invalid schemas (WidgetPanel shows "Invalid form") ----------

const invalid: Array<[string, string]> = [
    ['not JSON', '{"v":1,'],
    ['empty string', ''],
    ['not an object', '[]'],
    ['wrong version', '{"v":2,"fields":[]}'],
    ['missing fields', '{"v":1}'],
    ['bad id', '{"v":1,"fields":[{"id":"X","type":"text"}]}'],
    ['id too long', `{"v":1,"fields":[{"id":"${'a'.repeat(33)}","type":"text"}]}`],
    ['duplicate id', '{"v":1,"fields":[{"id":"a","type":"text"},{"id":"a","type":"text"}]}'],
    ['unknown type', '{"v":1,"fields":[{"id":"a","type":"date"}]}'],
    ['select without options', '{"v":1,"fields":[{"id":"a","type":"select","options":[]}]}'],
    ['select default not an option', '{"v":1,"fields":[{"id":"a","type":"select","default":"z","options":[{"value":"y"}]}]}'],
    ['number default out of range', '{"v":1,"fields":[{"id":"a","type":"number","default":-1,"min":0}]}'],
    ['number default not integer', '{"v":1,"fields":[{"id":"a","type":"number","default":1.5,"integer":true}]}'],
    ['min > max', '{"v":1,"fields":[{"id":"a","type":"number","min":5,"max":1}]}'],
    ['bad color default', '{"v":1,"fields":[{"id":"a","type":"color","default":"blue"}]}'],
    ['checkbox default string', '{"v":1,"fields":[{"id":"a","type":"checkbox","default":"true"}]}'],
    ['show_if self', '{"v":1,"fields":[{"id":"a","type":"text","show_if":{"field":"a","in":[""]}}]}'],
    ['show_if.in not strings', '{"v":1,"fields":[{"id":"a","type":"text"},{"id":"b","type":"text","show_if":{"field":"a","in":[1]}}]}'],
];
for (const [name, json] of invalid) {
    const result = parseFormSchema(json);
    check(`invalid: ${name}${result.ok ? '' : ` (${result.error})`}`, !result.ok);
}

console.log(`\n${passed} checks passed`);
