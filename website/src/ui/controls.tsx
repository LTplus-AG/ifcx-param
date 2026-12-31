/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** The inputs of a definition as controls: limits, steps, units and choices come from the definition itself. */

import { useId, useRef, useState, type CSSProperties } from 'react';
import { localised, type PanelInput, type StoredValue } from '../definition/definition.js';
import { fromSi } from '../definition/quantity.js';
import { UNIT_NAMES } from './format.js';
import { typedValue } from './limits.js';

interface ControlProps {
  input: PanelInput;
  value: StoredValue | undefined;
  /** This input changed last, so it is drawn in brass. */
  touched: boolean;
  disabled: boolean;
  onChange(value: StoredValue): void;
}

export const labelOf = (input: PanelInput) => localised(input.label, 'en') ?? input.id;

function NumberControl({ input, value, touched, disabled, onChange }: ControlProps) {
  const id = useId();
  const unit = input.unit ?? '1';
  const integer = input.kind === 'integer';
  const shown = typeof value === 'number' ? (integer ? String(value) : fromSi(value, unit)) : '';
  /** What is typed over `of`. A value that comes from elsewhere replaces it. */
  const [typed, setTyped] = useState<{ text: string; of: string }>();
  const draft = typed?.of === shown ? typed.text : undefined;
  /** Escape leaves the field as it was, and the blur that follows sends nothing. */
  const dropped = useRef(false);
  const send = (text: string) => {
    const next = typedValue(text, input);
    if (next !== undefined && next !== value) onChange(next);
  };
  const [min, max] = [Number(input.min ?? 0), Number(input.max ?? 100)];
  const share = max > min ? Math.min(1, Math.max(0, (Number(shown) - min) / (max - min))) : 0;
  return (
    <div className="control" data-touched={touched} data-disabled={disabled}>
      <label htmlFor={id}>{labelOf(input)}</label>
      <span className="control-value">
        <input
          type="text" inputMode="decimal" aria-label={`${labelOf(input)}, exact value`} disabled={disabled} value={draft ?? shown}
          style={{ width: `${Math.max(2, (draft ?? shown).length)}ch` }}
          onChange={(event) => setTyped({ text: event.target.value, of: shown })}
          onBlur={() => { if (draft !== undefined && !dropped.current) send(draft); dropped.current = false; setTyped(undefined); }}
          onKeyDown={(event) => {
            if (event.key !== 'Enter' && event.key !== 'Escape') return;
            dropped.current = event.key === 'Escape';
            event.currentTarget.blur();
          }}
        />
        {unit !== '1' && <span className="unit">{UNIT_NAMES[unit] ?? unit}</span>}
      </span>
      <input
        id={id} type="range" min={min} max={max} step={integer ? 1 : input.step ?? 'any'} value={Number(shown)} disabled={disabled}
        style={{ '--share': share } as CSSProperties} onChange={(event) => send(event.target.value)}
      />
    </div>
  );
}

function ChoiceControl({ input, value, touched, disabled, onChange }: ControlProps) {
  const name = useId();
  const options = input.options ?? [];
  const text = (label: (typeof options)[number]['label']) => (typeof label === 'string' ? label : localised(label, 'en') ?? '');
  return (
    <fieldset className="control choice" data-touched={touched} disabled={disabled}>
      <legend>{labelOf(input)}</legend>
      {options.length > 4 ? (
        <select value={String(value)} onChange={(event) => onChange(options[event.target.selectedIndex].value)} aria-label={labelOf(input)}>
          {options.map((option) => <option key={String(option.value)} value={String(option.value)}>{text(option.label)}</option>)}
        </select>
      ) : (
        <div className="segments">
          {options.map((option) => (
            <label key={String(option.value)}>
              <input type="radio" name={name} checked={option.value === value} onChange={() => onChange(option.value)} />
              <span>{text(option.label)}</span>
            </label>
          ))}
        </div>
      )}
    </fieldset>
  );
}

function SwitchControl({ input, value, touched, disabled, onChange }: ControlProps) {
  return (
    <label className="control switch" data-touched={touched} data-disabled={disabled}>
      <span>{labelOf(input)}</span>
      <input type="checkbox" role="switch" checked={value === true} aria-checked={value === true} disabled={disabled} onChange={(event) => onChange(event.target.checked)} />
      <i aria-hidden="true" />
    </label>
  );
}

export function InputControl(props: ControlProps) {
  switch (props.input.kind) {
    case 'quantity': case 'integer': return <NumberControl {...props} />;
    case 'choice': return <ChoiceControl {...props} />;
    case 'boolean': return <SwitchControl {...props} />;
    default: return null;
  }
}
