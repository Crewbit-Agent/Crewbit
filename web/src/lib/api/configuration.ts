// Configuration export, import and backup (#23). Appearance and notification preferences only.
import { apiRequest } from './auth';
import type { components } from './generated';

export type ConfigurationDocument = components['schemas']['ConfigurationDocument'];
export type ConfigurationBackup = components['schemas']['ConfigurationBackup'];

const path = '/api/v1/settings/configuration';
export const exportConfiguration = () => apiRequest<ConfigurationDocument>(path);
export const applyConfiguration = (document: unknown) =>
  apiRequest<ConfigurationDocument>(path, { method: 'PUT', body: JSON.stringify(document) });
export const configurationBackup = () => apiRequest<ConfigurationBackup>('/api/v1/settings/backup');
export const createConfigurationBackup = () => apiRequest<ConfigurationBackup>('/api/v1/settings/backup', { method: 'POST' });
