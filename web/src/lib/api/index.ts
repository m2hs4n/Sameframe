/**
 * Sameframe REST client: `import { rooms, ApiError, type RoomInfo } from '#lib/api';`
 * Everything here follows docs/PROTOCOL.md.
 */
export * from './types';
export { ApiError, isApiError, errorMessage, api, request, buildUrl } from './client';
export * as auth from './auth';
export * as admin from './admin';
export * as rooms from './rooms';
export * as media from './media';
export * as library from './library';
export * as uploads from './uploads';
export * as downloads from './downloads';
export * as site from './site';
export * as account from './account';
export { events } from './events';
