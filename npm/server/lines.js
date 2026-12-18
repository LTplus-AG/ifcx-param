/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The framing of the stdio transport: messages end at a newline.

/** The most bytes one message may hold: a document of 4 MiB escaped in a JSON string, with the
 * arguments beside it. */
export const MAX_LINE = 33_554_432;

// Replacing a broken byte would change a document without a word.
export const utf8 = new TextDecoder('utf-8', { fatal: true });

/**
 * The messages in `stream`, an async iterable of Buffers: `{text}` for each line that is not
 * blank, the last one with or without its newline, or `{problem}` for one that is not UTF-8 or is
 * longer than `max` bytes, which is dropped as it comes in and never held whole.
 */
export async function* lines(stream, max = MAX_LINE) {
  let parts = [];
  let length = 0;
  function* take() {
    const bytes = Buffer.concat(parts);
    const tooLong = length > max;
    parts = [];
    length = 0;
    if (tooLong) {
      yield { problem: `a message holds more than ${max} bytes` };
      return;
    }
    let text;
    try {
      text = utf8.decode(bytes).trim();
    } catch {
      yield { problem: 'a message is not UTF-8' };
      return;
    }
    if (text) yield { text };
  }
  for await (const chunk of stream) {
    let start = 0;
    while (start < chunk.length) {
      const newline = chunk.indexOf(10, start);
      const end = newline < 0 ? chunk.length : newline;
      length += end - start;
      if (length > max) parts = [];
      else parts.push(chunk.subarray(start, end));
      if (newline >= 0) yield* take();
      start = end + 1;
    }
  }
  yield* take();
}
