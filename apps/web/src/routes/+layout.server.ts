import { BRUSH_UPLOADS, GOOGLE_CLIENT_ID, GOOGLE_CLIENT_SECRET } from '$app/env/private';
import { isAdmin } from '#lib/server/admin.js';
import { communityEnabled } from '#lib/server/community.js';
import type { LayoutServerLoad } from './$types';

export const load: LayoutServerLoad = ({ locals }) => ({
	user: locals.user
		? { id: locals.user.id, name: locals.user.name, email: locals.user.email }
		: null,
	googleEnabled: !!(GOOGLE_CLIENT_ID && GOOGLE_CLIENT_SECRET),
	community: communityEnabled(),
	brushes: BRUSH_UPLOADS === 'on',
	admin: isAdmin(locals.user)
});
