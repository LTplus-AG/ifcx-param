/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** Numbers and digests as the page prints them. */

export const UNIT_NAMES: Readonly<Record<string, string>> = { deg: '°', m2: 'm²', m3: 'm³', cm2: 'cm²', cm3: 'cm³', mm2: 'mm²', mm3: 'mm³', '1': '' };

export const whole = (value: number) => Math.round(value).toLocaleString('en-US').replaceAll(',', '\u202f');

export function milliseconds(value: number): string {
  return value < 10 ? value.toFixed(2) : value < 100 ? value.toFixed(1) : value.toFixed(0);
}

/** The 64 hexadecimal digits of `sha256-…`. */
export const hexOf = (digest: string) => digest.replace(/^sha256-/, '');

/** Three significant digits, without an exponent. */
export function measured(value: number): string {
  if (value === 0) return '0';
  const places = Math.max(0, 2 - Math.floor(Math.log10(Math.abs(value))));
  return value.toFixed(Math.min(places, 6));
}

/** `outerBody` and `bowlCuts` as words. */
export const words = (id: string) => id.replace(/([a-z0-9])([A-Z])/g, '$1 $2').toLowerCase();

/** A line never ends inside `end-plate`: a word joiner, which has no width, follows the hyphen. */
export const unbroken = (text: string) => text.replace(/(?<=\w)-(?=\w)/g, '-\u2060');
