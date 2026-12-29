import { loadLegal } from '#lib/components/legal/load.ts';
import type { PageLoad } from './$types';

export const load: PageLoad = () => loadLegal('privacy');
