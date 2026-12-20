import type { components } from './generated';

export type HealthResponse = components['schemas']['HealthResponse'];
export type Problem = components['schemas']['Problem'];

/** Narrow untrusted health JSON without accepting host/build details. */
export function isHealthResponse(value: unknown): value is HealthResponse {
  return typeof value === 'object' && value !== null &&
    Object.keys(value).length === 1 && 'status' in value && value.status === 'ok';
}
