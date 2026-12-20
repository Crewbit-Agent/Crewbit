import { describe, expect, it } from 'vitest';
import { isHealthResponse } from './health';

describe('public health contract', () => {
  it('accepts only minimal liveness JSON', () => {
    expect(isHealthResponse({ status: 'ok' })).toBe(true);
  });
  it.each([null, undefined, [], 'ok', {}, { status: 'down' }, { status: 'ok', host: 'private' }])(
    'rejects invalid or over-informative response %j', (value) => {
      expect(isHealthResponse(value)).toBe(false);
    },
  );
});
