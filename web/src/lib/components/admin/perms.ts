import type { Capabilities, CapabilityFlag } from '#lib/api';

/** The four per-user capability flags, in display order (DESIGN §5.6). */
export const CAPABILITIES: {
	key: CapabilityFlag;
	label: string;
	short: string;
	description: string;
}[] = [
	{
		key: 'canCreateRooms',
		label: 'Create rooms',
		short: 'Rooms',
		description: 'Start new watch rooms.'
	},
	{
		key: 'canUpload',
		label: 'Upload',
		short: 'Upload',
		description: 'Upload files and create folders.'
	},
	{
		key: 'canDownload',
		label: 'Download',
		short: 'Download',
		description: 'Have the server download videos from links.'
	},
	{
		key: 'canManageLibrary',
		label: 'Manage library',
		short: 'Manage',
		description: 'Rename, move and delete anyone’s files.'
	}
];

export const NEW_USER_DEFAULTS: Capabilities = {
	canCreateRooms: true,
	canUpload: false,
	canDownload: false,
	canManageLibrary: false
};

/** Invite permission presets. */
export const PRESETS: { value: string; label: string; caps: Capabilities }[] = [
	{
		value: 'viewer',
		label: 'Viewer',
		caps: { canCreateRooms: false, canUpload: false, canDownload: false, canManageLibrary: false }
	},
	{
		value: 'host',
		label: 'Host',
		caps: { canCreateRooms: true, canUpload: false, canDownload: false, canManageLibrary: false }
	},
	{
		value: 'contributor',
		label: 'Contributor',
		caps: { canCreateRooms: true, canUpload: true, canDownload: true, canManageLibrary: false }
	}
];

export function matchPreset(c: Capabilities): string {
	return (
		PRESETS.find((p) => CAPABILITIES.every(({ key }) => p.caps[key] === c[key]))?.value ?? 'custom'
	);
}

const PAST: Record<CapabilityFlag, [string, string]> = {
	canCreateRooms: ['can now create rooms', 'can no longer create rooms'],
	canUpload: ['can now upload', 'can no longer upload'],
	canDownload: ['can now download from links', 'can no longer download from links'],
	canManageLibrary: ['can now manage the library', 'can no longer manage the library']
};

export function capabilityChange(name: string, key: CapabilityFlag, on: boolean): string {
	return `${name} ${PAST[key][on ? 0 : 1]}`;
}
