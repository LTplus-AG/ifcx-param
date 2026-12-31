/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { useId, type ReactNode } from 'react';
import { useStore } from 'zustand';
import { labelOf, InputControl } from './controls.js';
import { brokenLimits } from './limits.js';
import { currentValue, materialInputs, type ProductStore } from '../state/product.js';
import { alternatives, type Finish } from '../stage/finishes.js';

/** Inputs that a definition puts in its `details` group fold away. */
const DETAILS = 'details';

export function ParameterPanel({ product, title, children }: { product: ProductStore; title?: ReactNode; children?: ReactNode }) {
  const state = useStore(product);
  const { definition, flexed, refused, touched } = state;
  if (!definition) return null;
  const ui = (refused ?? flexed)?.ui ?? {};
  const controls = (details: boolean) => definition.inputs
    .filter((input) => input.kind !== 'reference' && (input.group === DETAILS) === details && ui[input.id]?.visible !== false)
    .map((input) => (
      <InputControl
        key={input.id} input={input} value={currentValue(state, input.id)} touched={touched === input.id}
        disabled={ui[input.id]?.enabled === false} onChange={(value) => product.set(input.id, value)}
      />
    ));
  const details = controls(true);
  return (
    <div className="panel">
      {title}
      <div className="controls">{controls(false)}</div>
      {details.length > 0 && (
        <details className="more">
          <summary>{details.length} more {details.length === 1 ? 'input' : 'inputs'}</summary>
          <div className="controls">{details}</div>
        </details>
      )}
      <Finishes product={product} />
      <Refusal product={product} />
      {children}
    </div>
  );
}

/** Below the controls, where it stays in sight and moves none of them away from under a finger. */
function Refusal({ product }: { product: ProductStore }) {
  const { definition, refused, flexed, error } = useStore(product);
  if (error) return <p className="refusal" role="alert"><b>The evaluation stopped.</b> {error}</p>;
  const failed = refused?.failedCheck ? definition?.checks.find((check) => check.id === refused.failedCheck) : undefined;
  if (refused) {
    return (
      <p className="refusal" role="alert">
        <b>The product refuses this.</b> {failed?.message?.en ?? brokenLimits(refused.message, definition) ?? refused.message}.
        <span>{refused.failedCheck && <>Check <code>{refused.failedCheck}</code> of the definition. </>}The model shows the last size that works.</span>
      </p>
    );
  }
  const warnings = definition?.checks.filter((check) => check.severity === 'warning' && flexed?.checks[check.id] === 'fail') ?? [];
  if (!warnings.length) return null;
  return <output className="refusal" data-severity="warning"><b>Worth a look.</b> {warnings.map((check) => check.message?.en).join('. ')}.</output>;
}

function Finishes({ product }: { product: ProductStore }) {
  const { definition, finishes, own, flexed } = useStore(product);
  // Two panels on the page can show the same product, and radio buttons of one name are one group.
  const group = useId();
  const drawn = new Set(flexed?.parts.map((part) => part.name));
  const inputs = materialInputs(definition).filter((input) => drawn.has(`Body.${input.id}`) && own[input.id] && alternatives(own[input.id]).length > 1);
  if (!inputs.length) return null;
  return (
    <div className="finishes">
      {inputs.map((input) => {
        return (
          <fieldset key={input.id}>
            <legend>{labelOf(input)}</legend>
            {alternatives(own[input.id]).map((finish) => (
              <label key={finish.id} title={finish.name}>
                <input type="radio" name={`${group}-${input.id}`} checked={finish.id === finishes[input.id]?.id} onChange={() => product.setFinish(input.id, finish)} aria-label={finish.name} />
                <i style={{ background: swatch(finish) }} aria-hidden="true" />
              </label>
            ))}
          </fieldset>
        );
      })}
    </div>
  );
}

/** A metal shows its highlight, and everything else its flat colour. */
function swatch({ color, metallic }: Finish): string {
  const rgb = (scale: number) => `rgb(${color.map((value) => Math.min(255, Math.round(value * 255 * scale))).join(' ')})`;
  return metallic > 0.5 ? `linear-gradient(125deg, ${rgb(0.55)} 8%, ${rgb(1.22)} 42%, ${rgb(0.7)} 58%, ${rgb(1.02)} 92%)` : rgb(1);
}
