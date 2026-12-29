import { api, seg } from './client';
import type {
	CreateRoomBody,
	RoomInfo,
	RoomLookup,
	RoomResponse,
	RoomsList,
	UpdateRoomBody
} from './types';

/** GET /rooms → mine / listed / recent (no room appears twice). */
export const listRooms = (signal?: AbortSignal) => api.get<RoomsList>('/rooms', { signal });

/** POST /rooms → 201. Needs canCreateRooms. */
export async function createRoom(body: CreateRoomBody): Promise<RoomInfo> {
	return (await api.post<RoomResponse>('/rooms', body)).room;
}

/** GET /rooms/:id → room + whether the caller is banned. */
export const getRoom = (id: string, signal?: AbortSignal) =>
	api.get<RoomLookup>(`/rooms/${seg(id)}`, { signal });

/** PATCH /rooms/:id (owner/admin) */
export async function updateRoom(id: string, body: UpdateRoomBody): Promise<RoomInfo> {
	return (await api.patch<RoomResponse>(`/rooms/${seg(id)}`, body)).room;
}

/** DELETE /rooms/:id → 204 (owner/admin) */
export const deleteRoom = (id: string) => api.del(`/rooms/${seg(id)}`);

/** Absolute ws(s):// URL of a room's WebSocket (`GET /api/rooms/:id/ws`). */
export function roomSocketUrl(id: string, loc: Pick<Location, 'protocol' | 'host'> = location) {
	const proto = loc.protocol === 'https:' ? 'wss:' : 'ws:';
	return `${proto}//${loc.host}/api/rooms/${seg(id)}/ws`;
}

/** POST /rooms/:id/guest-link/reset (owner/admin) → a new public link; the room's guests leave. */
export async function resetGuestLink(id: string): Promise<RoomInfo> {
	return (await api.post<RoomResponse>(`/rooms/${seg(id)}/guest-link/reset`)).room;
}
