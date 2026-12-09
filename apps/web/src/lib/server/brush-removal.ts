/**
 * Removing community packs (S21-T11, ADR-0018). Creators own their brushes, so removal is
 * theirs; Krayumi removes only for rule-breaking or legal reasons (takedowns).
 *
 * A removed pack goes at once from the website, the library feed and every favourite; its
 * files go from storage at once too (the sweep, S21-T02) unless another pack shares one.
 * Everyone who had it favourited gets a note in their library ({@link removedFor}): the app
 * drops its local copy on its next sync and says why ("Removed by its creator").
 * Deleting an account removes all of its packs the same way.
 */
import type { DB } from './db';
import type { BrushStore } from './brush-store/store';
import { logAction } from './brush-watch';

export type RemovedBy = 'creator' | 'krayumi';

/** How long a library keeps telling the app about a removal. */
export const REMOVAL_NOTE_DAYS = 180;

/** Removes one pack; returns whether there was one. */
export function removePack(
	db: DB,
	store: BrushStore,
	packId: string,
	by: RemovedBy,
	now = Date.now()
): boolean {
	const pack = db.prepare('SELECT name, owner_id FROM brush_packs WHERE id = ?').get(packId) as
		{ name: string; owner_id: string } | undefined;
	if (!pack) return false;
	db.transaction(() => {
		db.prepare(
			`INSERT OR REPLACE INTO brush_removals (user_id, pack_id, name, removed_by, removed_at)
			 SELECT user_id, ?, ?, ?, ? FROM brush_favourites WHERE pack_id = ?`
		).run(packId, pack.name, by, now, packId);
		store.deletePack(packId);
		if (by === 'creator')
			logAction(db, `creator:${pack.owner_id}`, 'remove', `pack:${packId}`, pack.name, now);
	})();
	// (its files now: unless another pack uses one)
	void store.sweep(now).catch((e) => console.error('brush-store sweep after removal failed:', e));
	return true;
}

/** Removes every pack an account published (its creator's choice: deleting the account). */
export function removeAllPacks(
	db: DB,
	store: BrushStore,
	userId: string,
	now = Date.now()
): number {
	const ids = db.prepare('SELECT id FROM brush_packs WHERE owner_id = ?').all(userId) as {
		id: string;
	}[];
	for (const { id } of ids) removePack(db, store, id, 'creator', now);
	return ids.length;
}

/** The packs removed from this account's favourites lately, for its library. */
export function removedFor(db: DB, userId: string, now = Date.now()) {
	db.prepare('DELETE FROM brush_removals WHERE removed_at < ?').run(
		now - REMOVAL_NOTE_DAYS * 86_400_000
	);
	return db
		.prepare(
			'SELECT pack_id AS id, name, removed_by AS removedBy, removed_at AS removedAt FROM brush_removals WHERE user_id = ? ORDER BY removed_at DESC'
		)
		.all(userId) as { id: string; name: string; removedBy: RemovedBy; removedAt: number }[];
}
