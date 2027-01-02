// Owner notification preferences (#23): thin client over /api/v1/settings/notifications.
import { apiRequest } from './auth';
import type { components } from './generated';

export type NotificationPreferences = components['schemas']['NotificationPreferences'];
export type NotificationSettings = components['schemas']['NotificationSettings'];

const path = '/api/v1/settings/notifications';
export const notificationSettings = () => apiRequest<NotificationSettings>(path);
export const saveNotificationSettings = (preferences: NotificationPreferences, revision: number) =>
  apiRequest<NotificationSettings>(path, { method: 'PUT', body: JSON.stringify({ preferences, revision }) });
